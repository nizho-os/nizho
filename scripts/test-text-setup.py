#!/usr/bin/env python3
"""Goes through the text setup (system/nizho-firstboot) on a made-up console, in a closed box (bubblewrap), with
stand-ins for the helper that makes the account and for every tool that would touch this computer."""
import os
from pathlib import Path
import pty
import select
import shutil
import subprocess
import tempfile
import time
import unittest

SCRIPT = Path(os.environ.get("NIZHO_FIRSTBOOT") or Path(__file__).resolve().parents[1] / "system/nizho-firstboot")


class TextSetup(unittest.TestCase):
    def setUp(self):
        self.dir = Path(tempfile.mkdtemp(prefix="nizho-text-setup-"))
        self.addCleanup(shutil.rmtree, self.dir)
        text = SCRIPT.read_text()
        for real, box in (("exec </dev/tty1 >/dev/tty1 2>&1\n", ""), ("/usr/libexec/nizho-oobe-apply", "/box/apply"), ("/var/lib/", "/box/")):
            self.assertIn(real, text)
            text = text.replace(real, box)
        (self.dir / "setup").write_text(text)
        for name in ("plymouth", "dmesg", "modprobe", "python3", "sleep"):
            (self.dir / name).write_text("#!/bin/sh\nexit 1\n")
        (self.dir / "systemctl").write_text('#!/bin/sh\necho "systemctl $*" >> /box/ran\n')
        self.helper("exit 0")

    def helper(self, then):
        (self.dir / "apply").write_text(f'#!/bin/bash\nIFS= read -r p\nprintf "%s|%s\\n" "$1" "$p" >> /box/ran\n{then}\n')
        for f in self.dir.iterdir():
            f.chmod(0o755)

    def go(self, *answers):
        """Types one answer for each question, and returns everything the console showed."""
        master, slave = pty.openpty()
        box = subprocess.Popen(["bwrap", "--unshare-all", "--die-with-parent", "--ro-bind", "/usr", "/usr", "--symlink", "usr/bin", "/bin", "--symlink", "usr/lib", "/lib", "--symlink", "usr/lib64", "/lib64",
                                "--proc", "/proc", "--dev", "/dev", "--tmpfs", "/tmp", "--bind", str(self.dir), "/box", "--setenv", "PATH", "/box:/usr/bin", "--setenv", "TERM", "linux", "/box/setup"],
                               stdin=slave, stdout=slave, stderr=slave, start_new_session=True)
        os.close(slave)
        said, seen, left, end = "", 0, list(answers), time.monotonic() + 30
        while time.monotonic() < end:
            ready, _, _ = select.select([master], [], [], 0.3)
            if ready:
                try:
                    said += os.read(master, 65536).decode(errors="replace")
                except OSError:
                    break
                continue
            if left and said[seen:].rstrip().endswith((">", "again.", "desktop.")):
                seen = len(said)
                os.write(master, left.pop(0).encode() + b"\n")
        box.kill()
        box.wait()
        os.close(master)
        self.assertEqual(left, [], said[-600:])
        return said

    def ran(self):
        return (self.dir / "ran").read_text().splitlines()

    def test_the_password_is_the_one_that_was_typed(self):
        self.go("ann", " two spaces ", " two spaces ", "1")
        self.assertEqual(self.ran(), ["ann| two spaces ", "systemctl reboot"])

    def test_a_failure_says_why_and_setup_starts_again(self):
        self.helper('[ "$1" = bob ] && exit 0\necho "nizho-oobe-apply: account already exists; choose a new username" >&2\nexit 2')
        said = self.go("ann", "long enough", "long enough", "1", "", "bob", "long enough", "long enough", "1")
        self.assertIn("account already exists; choose a new username", said)
        self.assertEqual(self.ran(), ["ann|long enough", "bob|long enough", "systemctl reboot"])

    def test_what_did_not_work_stays_on_the_screen(self):
        self.helper('echo "nizho-oobe-apply: warning: could not set the keyboard layout" >&2')
        said = self.go("ann", "long enough", "long enough", "1", "")
        after = said[said.index("ALL DONE!"):]
        self.assertIn("This did not work:", after)
        self.assertIn("could not set the keyboard layout", after)
        self.assertEqual(self.ran()[-1], "systemctl reboot")


if __name__ == "__main__":
    unittest.main()
