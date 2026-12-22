#!/usr/bin/env python3
"""Tests for system/nizho-flatpak-defaults: the sign-in step that gives a few Flatpak apps a setting once.

Everything runs in a temporary home. A stand-in `flatpak` records its arguments and writes the
override file the way Flatpak does; when the real flatpak is installed, one more test runs the real
`flatpak override --user` in that temporary home to check the file, the read-back and the undo.

    python3 -I scripts/test-flatpak-defaults.py
"""
import os
import shutil
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
SCRIPT = ROOT / "system" / "nizho-flatpak-defaults"
CONF = ROOT / "system" / "flatpak-defaults.conf"
KEY = "ZYPAK_ZYGOTE_STRATEGY_SPAWN"
BRAVE = "com.brave.Browser"

FAKE = r'''#!/bin/sh
# flatpak override --user --env=NAME=value app-id
echo "$*" >> "$FAKE_LOG"
[ -n "${FAKE_FAIL:-}" ] && exit 1
[ -n "${FAKE_HANG:-}" ] && sleep 60
env=$3; app=$4
d="$XDG_DATA_HOME/flatpak/overrides"; mkdir -p "$d"
grep -q '^\[Environment\]' "$d/$app" 2>/dev/null || printf '[Environment]\n' >> "$d/$app"
printf '%s\n' "${env#--env=}" >> "$d/$app"
'''


class Sandbox:
    def __init__(self, test, conf=None, real=False):
        self.dir = Path(tempfile.mkdtemp(prefix="nizho-fpd-"))
        test.addCleanup(shutil.rmtree, self.dir, ignore_errors=True)
        self.home = self.dir / "home"
        self.data = self.home / ".local/share"
        self.state = self.home / ".local/state/nizho/flatpak-defaults"
        self.log = self.dir / "flatpak.log"
        self.bin = self.dir / "bin"
        self.bin.mkdir()
        self.home.mkdir()
        if not real:
            (self.bin / "flatpak").write_text(FAKE)
            (self.bin / "flatpak").chmod(0o755)
        self.conf = self.dir / "list.conf"
        self.conf.write_text(conf if conf is not None else CONF.read_text())

    def env(self, **extra):
        env = {"PATH": "%s:/usr/bin:/bin" % self.bin, "HOME": str(self.home), "XDG_DATA_HOME": str(self.data),
               "XDG_STATE_HOME": str(self.home / ".local/state"), "NIZHO_FLATPAK_DEFAULTS": str(self.conf),
               "FAKE_LOG": str(self.log), "LC_ALL": "C"}
        env.update(extra)
        return env

    def run(self, **extra):
        return subprocess.run(["sh", str(SCRIPT)], env=self.env(**extra), capture_output=True, text=True, timeout=30)

    def override(self, app=BRAVE):
        return self.data / "flatpak/overrides" / app

    def calls(self):
        return self.log.read_text().splitlines() if self.log.exists() else []


class TheShippedList(unittest.TestCase):
    def test_only_brave_and_only_the_tab_start_setting(self):
        lines = [l for l in CONF.read_text().splitlines() if l.strip() and not l.startswith("#")]
        self.assertEqual(lines, ["%s %s=0" % (BRAVE, KEY)])

    def test_the_list_never_turns_graphics_acceleration_off(self):
        text = "\n".join(l for l in CONF.read_text().splitlines() if not l.startswith("#"))
        for word in ("disable-gpu", "ozone", "LIBGL", "--command", "filesystem", "socket", "device"):
            self.assertNotIn(word, text)

    def test_the_list_says_what_the_setting_costs_and_how_to_undo_it(self):
        text = CONF.read_text()
        for needle in ("more memory", "graphics process", "--unset-env=%s %s" % (KEY, BRAVE), "is not known"):
            self.assertIn(needle, text)


class FirstSignIn(unittest.TestCase):
    def test_it_sets_the_value_once_through_flatpak_override_for_the_person(self):
        s = Sandbox(self)
        r = s.run()
        self.assertEqual(r.returncode, 0, r.stderr)
        self.assertEqual(s.calls(), ["override --user --env=%s=0 %s" % (KEY, BRAVE)])
        self.assertEqual(s.override().read_text(), "[Environment]\n%s=0\n" % KEY)
        self.assertEqual(s.state.read_text(), "%s %s\n" % (BRAVE, KEY))

    def test_a_second_sign_in_does_nothing(self):
        s = Sandbox(self)
        s.run()
        s.run()
        self.assertEqual(len(s.calls()), 1)

    def test_other_settings_in_the_same_file_are_kept(self):
        s = Sandbox(self)
        s.override().parent.mkdir(parents=True)
        s.override().write_text("[Context]\nfilesystems=!home;\n")
        s.run()
        self.assertEqual(s.override().read_text(), "[Context]\nfilesystems=!home;\n[Environment]\n%s=0\n" % KEY)


class ThePersonsChoiceWins(unittest.TestCase):
    def test_a_value_they_set_themselves_is_left_alone(self):
        s = Sandbox(self)
        s.override().parent.mkdir(parents=True)
        s.override().write_text("[Environment]\n%s=1\n" % KEY)
        s.run()
        self.assertEqual(s.calls(), [])
        self.assertEqual(s.override().read_text(), "[Environment]\n%s=1\n" % KEY)

    def test_an_unset_they_made_is_left_alone(self):
        s = Sandbox(self)
        s.override().parent.mkdir(parents=True)
        s.override().write_text("[Context]\nunset-environment=%s;\n" % KEY)
        s.run()
        self.assertEqual(s.calls(), [])

    def test_removing_the_setting_later_stays_removed(self):
        s = Sandbox(self)
        s.run()
        s.override().unlink()                       # flatpak override --user --reset
        s.run()
        self.assertEqual(len(s.calls()), 1)
        self.assertFalse(s.override().exists())

    def test_changing_the_value_later_stays_changed(self):
        s = Sandbox(self)
        s.run()
        s.override().write_text("[Environment]\n%s=1\n" % KEY)
        s.run()
        self.assertEqual(s.override().read_text(), "[Environment]\n%s=1\n" % KEY)


class WhenThingsGoWrong(unittest.TestCase):
    def test_a_failing_flatpak_is_tried_again_at_the_next_sign_in(self):
        s = Sandbox(self)
        r = s.run(FAKE_FAIL="1")
        self.assertEqual(r.returncode, 0)
        self.assertIn("will try at the next sign-in", r.stderr)
        self.assertFalse(s.state.exists())
        s.run()
        self.assertEqual(len(s.calls()), 2)
        self.assertTrue(s.override().exists())

    def test_no_flatpak_or_no_list_ends_quietly(self):
        s = Sandbox(self)
        (s.bin / "flatpak").unlink()
        r = subprocess.run(["/bin/sh", str(SCRIPT)], env=s.env(PATH=str(s.bin)), capture_output=True, text=True)
        self.assertEqual((r.returncode, r.stdout, r.stderr), (0, "", ""))
        s2 = Sandbox(self)
        s2.conf.unlink()
        r = s2.run()
        self.assertEqual((r.returncode, s2.calls()), (0, []))

    def test_lines_that_are_not_app_and_setting_are_skipped_not_run(self):
        s = Sandbox(self, conf="# note\n\norg.example.App\norg.example.App A=1 extra\n"
                               "org.example.App;rm X=1\n../../etc X=1\norg.example.Ok GOOD_ONE=yes\n")
        r = s.run()
        self.assertEqual(r.returncode, 0)
        self.assertEqual(s.calls(), ["override --user --env=GOOD_ONE=yes org.example.Ok"])
        self.assertEqual(sorted(p.name for p in (s.data / "flatpak/overrides").iterdir()), ["org.example.Ok"])

    def test_a_hanging_flatpak_cannot_hold_sign_in(self):
        src = SCRIPT.read_text()
        self.assertIn("timeout 10 flatpak override", src)


@unittest.skipUnless(shutil.which("flatpak"), "the real flatpak is not installed")
class WithTheRealFlatpak(unittest.TestCase):
    def test_the_file_reads_back_and_an_unset_by_the_person_sticks(self):
        s = Sandbox(self, real=True)
        r = s.run()
        self.assertEqual(r.returncode, 0, r.stderr)
        self.assertIn("%s=0" % KEY, s.override().read_text())
        show = subprocess.run(["flatpak", "override", "--user", "--show", BRAVE], env=s.env(), capture_output=True, text=True)
        self.assertIn("%s=0" % KEY, show.stdout)
        # The undo the list names:
        undo = subprocess.run(["flatpak", "override", "--user", "--unset-env=" + KEY, BRAVE], env=s.env(), capture_output=True, text=True)
        self.assertEqual(undo.returncode, 0, undo.stderr)
        after = s.override().read_text()
        self.assertNotIn("%s=0" % KEY, after)
        s.run()
        self.assertEqual(s.override().read_text(), after)


if __name__ == "__main__":
    unittest.main(verbosity=1)
