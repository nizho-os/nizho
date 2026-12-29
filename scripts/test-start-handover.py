"""From the logo to the desktop without a black screen in between: the units and the script that ends the logo.

    python3 -I scripts/test-start-handover.py

Needs systemd-analyze for one test (skipped without it). This proves the order systemd works out and what the
script does with a stand-in plymouth. That the last picture stays on a real screen needs a laptop.
"""
import os
import re
import shutil
import socket
import subprocess
import tempfile
import time
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
SYSTEM = ROOT / "system" / "systemd"
DROPIN = SYSTEM / "sddm.service.d" / "10-nizho-keep-logo.conf"
UNIT = SYSTEM / "nizho-logo-end.service"
SCRIPT = ROOT / "system" / "nizho-logo-end"


class Units(unittest.TestCase):
    def test_the_sign_in_service_lets_go_of_the_screen_and_does_not_clear_it(self):
        text = DROPIN.read_text()
        self.assertRegex(text, r"(?m)^Conflicts=plymouth-quit\.service$")
        self.assertRegex(text, r"(?m)^ExecStartPre=-/usr/bin/timeout \d+ /usr/bin/plymouth deactivate$")
        # If the sign-in screen cannot start, the logo must not hide the console.
        self.assertRegex(text, r"(?m)^OnFailure=plymouth-quit\.service$")
        self.assertRegex(text, r"(?m)^Wants=nizho-logo-end\.service$")

    def test_the_image_installs_them(self):
        text = (ROOT / "Containerfile").read_text()
        for line in ("COPY system/systemd/sddm.service.d/10-nizho-keep-logo.conf /usr/lib/systemd/system/sddm.service.d/10-nizho-keep-logo.conf",
                     "COPY system/systemd/nizho-logo-end.service /usr/lib/systemd/system/nizho-logo-end.service",
                     "COPY system/nizho-logo-end /usr/libexec/nizho-logo-end"):
            self.assertIn(line + "\n", text)
        self.assertRegex(text, r"chmod 755 [^\n]*(\\\n[^\n]*)*/usr/libexec/nizho-logo-end")

    def test_the_logo_goes_first_while_the_computer_stops_and_its_pictures_are_read_ahead(self):
        text = (ROOT / "Containerfile").read_text()
        for unit in ("reboot", "poweroff"):
            self.assertIn("COPY system/systemd/plymouth-reboot.service.d/10-nizho-first.conf "
                          f"/usr/lib/systemd/system/plymouth-{unit}.service.d/10-nizho-first.conf\n", text)
        self.assertRegex((SYSTEM / "plymouth-reboot.service.d/10-nizho-first.conf").read_text(), r"(?m)^Nice=-10$")
        self.assertIn("COPY system/systemd/nizho-logo-ahead.service /usr/lib/systemd/system/nizho-logo-ahead.service\n", text)
        self.assertRegex(text, r"systemctl enable [^\n]*nizho-logo-ahead\.service")
        ahead = (SYSTEM / "nizho-logo-ahead.service").read_text()
        self.assertIn("/usr/share/plymouth/themes/nizho/", ahead)
        self.assertRegex(ahead, r"(?m)^DefaultDependencies=no$")       # with them it would wait for sysinit.target, which wants it

    @unittest.skipUnless(shutil.which("systemd-analyze"), "systemd-analyze not installed")
    def test_systemd_accepts_them(self):
        with tempfile.TemporaryDirectory() as tmp:
            d = Path(tmp)
            (d / "sddm.service.d").mkdir()
            shutil.copy(DROPIN, d / "sddm.service.d")
            (d / UNIT.name).write_text(re.sub(r"/usr/libexec/\S+", "/usr/bin/true", UNIT.read_text()))
            (d / "sddm.service").write_text("[Service]\nExecStart=/usr/bin/true\n")
            (d / "plymouth-quit.service").write_text("[Service]\nType=oneshot\nExecStart=/usr/bin/true\n")
            r = subprocess.run(["systemd-analyze", "verify", "--man=no", "--recursive-errors=no", str(d / "sddm.service"), str(d / UNIT.name)],
                               capture_output=True, text=True, env={"PATH": os.environ["PATH"], "SYSTEMD_UNIT_PATH": f"{d}:"})
            said = [x for x in r.stderr.splitlines() if "nizho" in x or "sddm" in x]
            self.assertEqual(said, [])


class Script(unittest.TestCase):
    def run_script(self, socket_after=None, wait="2"):
        with tempfile.TemporaryDirectory() as tmp:
            d = Path(tmp)
            (d / "run" / "1000").mkdir(parents=True)
            log = d / "log"
            fake = d / "plymouth"
            fake.write_text(f'#!/bin/sh\necho "$*" >> "{log}"\n')
            fake.chmod(0o755)
            began = time.monotonic()
            p = subprocess.Popen(["sh", str(SCRIPT)], env={"PATH": "/usr/bin:/bin", "NIZHO_RUN": str(d / "run"), "NIZHO_PLYMOUTH": str(fake),
                                                           "NIZHO_WAIT": wait, "NIZHO_SETTLE": "0.2"})
            if socket_after is not None:
                time.sleep(socket_after)
                s = socket.socket(socket.AF_UNIX)
                s.bind(str(d / "run" / "1000" / "wayland-0"))
                s.close()       # the file stays
            self.assertEqual(p.wait(20), 0)
            return time.monotonic() - began, log.read_text().splitlines()

    def test_the_logo_ends_once_a_desktop_draws_and_leaves_its_picture(self):
        took, said = self.run_script(socket_after=0.5, wait="15")
        self.assertEqual(said, ["quit --retain-splash"])
        self.assertGreater(took, 0.5)
        self.assertLess(took, 5)

    def test_it_ends_the_logo_even_when_no_desktop_comes(self):
        took, said = self.run_script(wait="1")
        self.assertEqual(said, ["quit"])
        self.assertLess(took, 5)


class NoLogo(unittest.TestCase):
    """SDDM started a second time: the logo's daemon is gone, and ending it must not leave a failed unit."""

    def code(self, plymouth):
        with tempfile.TemporaryDirectory() as tmp:
            d = Path(tmp)
            (d / "run").mkdir()
            fake = d / "plymouth"
            fake.write_text("#!/bin/sh\n" + plymouth)
            fake.chmod(0o755)
            return subprocess.run(["sh", str(SCRIPT)], timeout=20, capture_output=True,
                                  env={"PATH": "/usr/bin:/bin", "NIZHO_RUN": str(d / "run"), "NIZHO_PLYMOUTH": str(fake),
                                       "NIZHO_WAIT": "1", "NIZHO_SETTLE": "0"}).returncode

    def test_no_daemon_is_no_failure(self):
        self.assertEqual(self.code("exit 1\n"), 0)     # the real client: 1 for quit and for --ping when no daemon answers

    def test_a_daemon_that_will_not_quit_still_is(self):
        self.assertNotEqual(self.code('[ "$1" = --ping ]\n'), 0)


if __name__ == "__main__":
    unittest.main(verbosity=1)
