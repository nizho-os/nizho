#!/usr/bin/env python3
"""App Library's service starts on a network that does not answer, and Flathub is entered all the same.

    python3 -I scripts/test-archon-start.py

The line of archon-service.service that enters Flathub is run with the real flatpak, for one person in a temporary
home (--user in place of --system), against a server on this computer that accepts a connection and never answers.
No bus, no screen, nothing outside the temporary folder, no network.
"""
import os
import shlex
import shutil
import socket
import subprocess
import tempfile
import threading
import time
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
UNIT = ROOT / "archon-service" / "archon-service.service"
REPO = ROOT / "integrations" / "archon" / "flathub.flatpakrepo"
SHIPPED = "/usr/share/nizho/flathub.flatpakrepo"


def before_start():
    lines = [l.split("=", 1)[1] for l in UNIT.read_text().splitlines() if l.startswith("ExecStartPre=")]
    assert len(lines) == 1, lines
    return lines[0]


class Silent:
    """A server that takes every connection and says nothing; `closed`: nobody listens at all."""

    def __init__(self, closed=False):
        self.listener = socket.socket()
        self.listener.bind(("127.0.0.1", 0))
        self.port = self.listener.getsockname()[1]
        self.held = []
        if closed:
            self.listener.close()
        else:
            self.listener.listen(16)
            threading.Thread(target=self.take, daemon=True).start()

    def take(self):
        try:
            while True:
                self.held.append(self.listener.accept()[0])
        except OSError:
            pass

    def close(self):
        self.listener.close()
        for held in self.held:
            held.close()


class ArchonStart(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory(prefix="nizho-archon-start-")
        self.addCleanup(tmp.cleanup)
        self.home = Path(tmp.name)
        (self.home / "run").mkdir(mode=0o700)
        self.env = {"PATH": "/usr/bin:/bin", "HOME": str(self.home), "XDG_RUNTIME_DIR": str(self.home / "run"), "LC_ALL": "C"}

    def start(self, server, limit=25):
        """Run the line as systemd does. (what systemd makes of it: True = the service goes on to start, seconds)."""
        repo = self.home / "flathub.flatpakrepo"
        repo.write_text("".join(f"Url=http://127.0.0.1:{server.port}/repo/\n" if l.startswith("Url=") else l
                                for l in REPO.read_text().splitlines(True) if not l.startswith("Icon=")))
        line = before_start()
        may_fail = line.startswith("-")
        argv = [str(repo) if a == SHIPPED else "--user" if a == "--system" else a for a in shlex.split(line.lstrip("-"))]
        self.assertIn("--user", argv)
        self.assertIn(str(repo), argv)
        began = time.monotonic()
        run = subprocess.Popen(argv, env=self.env, stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL,
                               start_new_session=True)
        try:
            code = run.wait(limit)
        except subprocess.TimeoutExpired:
            os.killpg(run.pid, 9)
            run.wait()
            return False, time.monotonic() - began      # systemd's own limit ends the start as failed
        return code == 0 or may_fail, time.monotonic() - began

    def sources(self):
        listed = subprocess.run(["flatpak", "remotes", "--user", "--columns=name"], env=self.env, capture_output=True, text=True, timeout=30)
        return listed.stdout.split()

    def test_the_line_has_a_time_limit_and_may_fail(self):
        self.assertEqual(before_start(), "-/usr/bin/timeout -k 5 10 /usr/bin/flatpak remote-add --system --if-not-exists flathub " + SHIPPED)
        unit = UNIT.read_text()
        self.assertIn("\nExecStart=/usr/libexec/nizho-archon-service\n", unit)
        self.assertIn(f"COPY integrations/archon/flathub.flatpakrepo {SHIPPED}\n", (ROOT / "Containerfile").read_text())

    @unittest.skipUnless(shutil.which("flatpak") and os.path.exists("/usr/bin/timeout"), "flatpak or timeout is not installed here")
    def test_a_network_that_does_not_answer(self):
        server = Silent()
        self.addCleanup(server.close)
        goes_on, seconds = self.start(server)
        self.assertTrue(goes_on, f"the start failed after {seconds:.0f} s")
        self.assertLess(seconds, 17)
        self.assertEqual(self.sources(), ["flathub"], "Flathub is entered although the server never answered")
        asked = len(server.held)
        self.assertGreater(asked, 0, "the server was not asked at all: this test tested nothing")
        # The next start: the entry is there, so nobody is asked and nothing waits.
        goes_on, seconds = self.start(server)
        self.assertTrue(goes_on)
        self.assertLess(seconds, 5)
        self.assertEqual(len(server.held), asked)

    @unittest.skipUnless(shutil.which("flatpak") and os.path.exists("/usr/bin/timeout"), "flatpak or timeout is not installed here")
    def test_no_network_and_then_one(self):
        goes_on, seconds = self.start(Silent(closed=True))
        self.assertTrue(goes_on)
        self.assertLess(seconds, 9)
        self.assertEqual(self.sources(), ["flathub"])

    @unittest.skipUnless(shutil.which("flatpak") and os.path.exists("/usr/bin/timeout"), "flatpak or timeout is not installed here")
    def test_an_entry_that_could_not_be_written_is_tried_again_at_the_next_start(self):
        """Here: the folder of the person's apps cannot be written to. The service still starts."""
        if os.geteuid() == 0:
            self.skipTest("root can write everywhere")
        share = self.home / ".local" / "share"
        share.mkdir(parents=True)
        share.chmod(0o500)
        self.addCleanup(share.chmod, 0o700)
        closed = Silent(closed=True)
        goes_on, _ = self.start(closed)
        self.assertTrue(goes_on)
        self.assertEqual(self.sources(), [])
        share.chmod(0o700)
        goes_on, _ = self.start(closed)
        self.assertTrue(goes_on)
        self.assertEqual(self.sources(), ["flathub"])


if __name__ == "__main__":
    unittest.main()
