#!/usr/bin/env python3
"""Exercise nizho-sleep-again with a fake busctl and systemctl. Nothing here sleeps.

Run: python3 scripts/test-sleep-again.py
"""
from pathlib import Path
import os
import subprocess
import tempfile
import unittest

ROOT = Path(__file__).resolve().parent.parent
SCRIPT = ROOT / "system" / "nizho-sleep-again"


class SleepAgain(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.dir = Path(tmp.name)
        self.tool("busctl", '[ "$*" = "get-property org.freedesktop.login1 /org/freedesktop/login1 org.freedesktop.login1.Manager LidClosed" ] || exit 9\n[ -n "$LID" ] || exit 1\necho "b $LID"')
        self.tool("systemctl", 'echo "$@" >> "$CALLS"')

    def tool(self, name, body):
        path = self.dir / name
        path.write_text("#!/bin/sh\n" + body + "\n")
        path.chmod(0o755)

    def run_it(self, lid, up=1000):
        (self.dir / "uptime").write_text(f"{up}.12 5.0\n")
        env = {"PATH": f"{self.dir}:/usr/bin:/bin", "LID": lid, "CALLS": str(self.dir / "calls"), "NIZHO_SLEEP_WAIT": "0",
               "NIZHO_SLEEP_COUNT": str(self.dir / "count"), "NIZHO_UPTIME": str(self.dir / "uptime")}
        return subprocess.run(["sh", str(SCRIPT)], env=env, capture_output=True, text=True, timeout=10)

    def calls(self):
        path = self.dir / "calls"
        return path.read_text().splitlines() if path.exists() else []

    def test_open_lid_stays_awake(self):
        p = self.run_it("false")
        self.assertEqual((p.returncode, self.calls()), (0, []))

    def test_closed_lid_sleeps_again(self):
        p = self.run_it("true")
        self.assertEqual((p.returncode, self.calls()), (0, ["suspend"]))

    def test_unknown_lid_stays_awake(self):
        self.assertNotEqual(self.run_it("").returncode, 0)
        self.assertEqual(self.calls(), [])

    def test_three_tries_then_awake_then_a_new_start_later(self):
        for up in (1000, 1020, 1040, 1060):
            self.assertEqual(self.run_it("true", up).returncode, 0)
        self.assertEqual(len(self.calls()), 3)
        self.run_it("true", 1301)
        self.assertEqual(len(self.calls()), 4)

    def test_a_broken_count_starts_over(self):
        (self.dir / "count").write_text("x y\n")
        self.run_it("true")
        self.assertEqual(self.calls(), ["suspend"])

    def test_one_try_and_the_retry_belong_together(self):
        """One without the other leaves a closed laptop awake, or an open one asleep."""
        conf = (ROOT / "system/systemd/sleep.conf.d/10-nizho-one-try.conf").read_text().splitlines()
        self.assertEqual([l for l in conf if l and not l.startswith("#")], ["[Sleep]", "SuspendState=mem"])
        drop = (ROOT / "system/systemd/systemd-suspend.service.d/50-nizho-sleep-again.conf").read_text()
        self.assertIn("OnFailure=nizho-sleep-again.service", drop)
        image = (ROOT / "Containerfile").read_text()
        for target in ("/usr/libexec/nizho-sleep-again", "/usr/lib/systemd/system/nizho-sleep-again.service",
                       "/usr/lib/systemd/system/systemd-suspend.service.d/50-nizho-sleep-again.conf",
                       "/usr/lib/systemd/sleep.conf.d/10-nizho-one-try.conf"):
            self.assertRegex(image, rf"(?m)^COPY (--chmod=755 )?system/\S+ {target}$")


if __name__ == "__main__":
    unittest.main()
