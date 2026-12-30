#!/usr/bin/env python3
"""KDE's pickup of old crashes runs only while a crash waits to be shown (system/systemd/drkonqi-pickup).

    python3 -I scripts/test-crash-pickup.py

The condition is asked of the real `systemd-analyze condition`, with a temporary folder as the person's cache.
No unit is started and no session is touched.
"""
import os
import shutil
import subprocess
import tempfile
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
DROPIN = ROOT / "system/systemd/drkonqi-pickup/50-nizho-waiting-only.conf"
# What Fedora's plasma-drkonqi 6.8.4 ships, without its comments.
FEDORA = """[Unit]
Description=Consume pending crashes using DrKonqi
PartOf=graphical-session.target
Requires=drkonqi-coredump-launcher.socket
After=plasma-core.target
After=drkonqi-coredump-launcher.socket
ConditionUser=!@system

[Service]
ExecStart=/usr/libexec/drkonqi-coredump-processor --settle-first --pickup --uid %U
RuntimeMaxSec=30 minutes

[Install]
WantedBy=plasma-core.target
"""


def conditions(text):
    return [l for l in text.splitlines() if l.startswith(("Condition", "Assert"))]


class CrashPickup(unittest.TestCase):
    def test_the_image_gets_the_file_under_kdes_unit(self):
        build = (ROOT / "Containerfile").read_text()
        self.assertEqual(build.count("COPY system/systemd/drkonqi-pickup/50-nizho-waiting-only.conf "
                                     "/usr/lib/systemd/user/drkonqi-coredump-pickup.service.d/50-nizho-waiting-only.conf\n"), 1)

    def test_it_adds_one_condition_and_changes_nothing_else(self):
        lines = [l for l in DROPIN.read_text().splitlines() if l and not l.startswith("#")]
        self.assertEqual(lines, ["[Unit]", "ConditionPathExistsGlob=%C/kcrash-metadata/*.ini"])

    def test_the_crash_that_arrives_while_the_desktop_runs_is_not_touched(self):
        """That one goes from systemd-coredump to the launcher socket; neither unit gets a file of ours."""
        build = (ROOT / "Containerfile").read_text()
        for unit in ("drkonqi-coredump-processor@.service", "drkonqi-coredump-launcher.socket", "drkonqi-coredump-launcher@.service"):
            self.assertNotIn(unit, build)

    @unittest.skipUnless(shutil.which("systemd-analyze"), "systemd-analyze is not installed here")
    def test_it_runs_only_while_a_kde_crash_waits(self):
        with tempfile.TemporaryDirectory(prefix="nizho-pickup-") as tmp:
            cache = Path(tmp) / "cache"
            cache.mkdir()
            env = {"PATH": "/usr/bin:/bin", "HOME": tmp, "XDG_CACHE_HOME": str(cache), "XDG_RUNTIME_DIR": tmp}

            def met():
                # ConditionUser of KDE's unit is true for a person; the rest is what the two files say together.
                asked = [c for c in conditions(FEDORA) + conditions(DROPIN.read_text()) if not c.startswith("ConditionUser")]
                self.assertEqual(len(asked), 1)
                return subprocess.run(["systemd-analyze", "--user", "condition", *asked], env=env, capture_output=True,
                                      text=True, timeout=30).returncode == 0

            self.assertFalse(met(), "a new computer has no such folder")
            (cache / "kcrash-metadata").mkdir()
            self.assertFalse(met(), "an empty folder")
            (cache / "kcrash-metadata" / "note.txt").write_text("")
            self.assertFalse(met(), "another file")
            waiting = cache / "kcrash-metadata" / "kwrite.0123.456.ini"
            waiting.write_text("[KCrash]\n")
            self.assertTrue(met(), "a crash that waits")
            waiting.unlink()
            self.assertFalse(met(), "the helper removed the file after looking at the crash")


if __name__ == "__main__":
    unittest.main()
