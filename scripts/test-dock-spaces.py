#!/usr/bin/env python3
"""nizho-dock-spaces: takes the spaces switcher out of the top bar for the Ribbon Dock and puts it back for Classic.
dbus-send is replaced by a recorder, so nothing talks to a real plasmashell."""
import os, subprocess, tempfile, unittest
from pathlib import Path

SCRIPT = Path(__file__).resolve().parent.parent / "system" / "nizho-dock-spaces"

FAKE = """#!/bin/sh
case "$*" in
    *NameHasOwner*) echo "   boolean true" ;;
    *) printf '%s\\n' "$*" >> "$FAKE_LOG" ;;
esac
"""


class Spaces(unittest.TestCase):
    def setUp(self):
        self.t = tempfile.TemporaryDirectory()
        r = Path(self.t.name)
        (r / "bin").mkdir()
        (r / "bin" / "dbus-send").write_text(FAKE)
        (r / "bin" / "dbus-send").chmod(0o755)
        self.log = r / "log"
        self.cfg = r / "cfg"
        self.cfg.mkdir()
        self.env = dict(PATH="/usr/bin:/bin", XDG_CONFIG_HOME=str(self.cfg), NIZHO_DBUS_SEND=str(r / "bin" / "dbus-send"),
                        FAKE_LOG=str(self.log), HOME=str(r), XDG_RUNTIME_DIR=str(self.cfg),
                        NIZHO_DOCK_SWITCH=str(SCRIPT.with_name("nizho-dock-switch")), NIZHO_SYSTEMCTL=str(r / "bin" / "systemctl"))   # no systemd is asked
        # nizho-panels.service is active for the first $PANELS_FOR questions; everything else succeeds
        (r / "bin" / "systemctl").write_text("""#!/bin/sh
case "$*" in *nizho-panels.service*) ;; *) exit 0 ;; esac
echo asked >> "$FAKE_LOG"
[ "$(grep -c asked "$FAKE_LOG")" -le "${PANELS_FOR:-0}" ]
""")
        (r / "bin" / "systemctl").chmod(0o755)

    def tearDown(self):
        self.t.cleanup()

    def run_script(self, *a):
        return subprocess.run(["sh", str(SCRIPT), *a], env=self.env, capture_output=True, text=True, timeout=30)

    def sent(self):
        return [l for l in self.log.read_text().splitlines() if l != "asked"] if self.log.exists() else []

    def test_off_removes_the_switcher_and_on_adds_it_back(self):
        self.assertEqual(self.run_script("off").returncode, 0)
        self.assertEqual(len(self.sent()), 1)
        self.assertIn("x.remove()", self.sent()[0])
        self.assertNotIn("addWidget", self.sent()[0])
        self.assertEqual(self.run_script("on").returncode, 0)
        self.assertIn('addWidget("org.nizho.spaces")', self.sent()[1])
        self.assertIn("org.kde.plasma.pager", self.sent()[1])     # a bar that has a pager already is left alone

    def choose(self, dock):
        (self.cfg / "nizho").mkdir(exist_ok=True)
        (self.cfg / "nizho" / "dock").write_text(dock + "\n")

    def test_sync_runs_once_per_account(self):
        self.choose("ribbon")
        self.assertEqual(self.run_script("sync").returncode, 0)
        self.assertEqual(len(self.sent()), 1)
        self.assertTrue((self.cfg / "nizho" / "dock-spaces-done").exists())
        self.run_script("sync")
        self.assertEqual(len(self.sent()), 1)            # the mark stops a second run
        self.run_script("sync", "--again")
        self.assertEqual(len(self.sent()), 2)            # the first-run layout asks again, after it added the switcher

    def test_sync_waits_until_the_bars_are_there(self):
        self.choose("ribbon")
        self.env["PANELS_FOR"] = "2"
        self.assertEqual(self.run_script("sync").returncode, 0)
        lines = self.log.read_text().splitlines()
        self.assertEqual(lines[:3], ["asked"] * 3)
        self.assertEqual(len(lines), 4)
        self.assertIn("x.remove()", lines[3])

    def test_sync_leaves_the_switcher_when_classic_is_the_dock(self):
        self.assertEqual(self.run_script("sync").returncode, 0)       # never chosen: Classic
        self.choose("classic")
        self.assertEqual(self.run_script("sync", "--again").returncode, 0)
        self.assertEqual(self.sent(), [])
        self.choose("ribbon")                                          # chosen later: the switcher goes at the next sign-in
        self.run_script("sync")
        self.assertEqual(len(self.sent()), 1)

    def test_sync_leaves_the_switcher_after_a_fallback(self):
        self.choose("ribbon")
        (self.cfg / "nizho-dock-fallback-done").write_text("")
        self.assertEqual(self.run_script("sync").returncode, 0)
        self.assertEqual(self.sent(), [])
        self.assertFalse((self.cfg / "nizho" / "dock-spaces-done").exists())

    def test_the_mark_says_that_the_bars_have_no_switcher(self):
        mark = self.cfg / "nizho" / "dock-spaces-done"
        self.run_script("off")
        self.assertTrue(mark.exists())
        self.run_script("on")
        self.assertFalse(mark.exists())
        # Classic chosen in an older version, which left the mark: a new screen's bar would miss the switcher
        self.choose("classic")
        mark.write_text("")
        self.assertEqual(self.run_script("sync").returncode, 0)
        self.assertFalse(mark.exists())
        self.assertEqual(len(self.sent()), 2)

    def test_unknown_argument_is_refused(self):
        r = self.run_script("bogus")
        self.assertEqual(r.returncode, 2)
        self.assertIn("usage", r.stderr)


if __name__ == "__main__":
    unittest.main()
