#!/usr/bin/env python3
"""The light and dark button of the quick settings: what it starts, and that a switch that did not work is told.

    python3 -I scripts/test-look-button.py
"""
import re
import subprocess
import tempfile
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
SCRIPT = ROOT / "system" / "nizho-look-button"
UI = ROOT / "desktop/plasma-quicksettings/contents/ui"


class LookButton(unittest.TestCase):
    def press(self, look, switch):
        """(exit status, what the switch was asked for, the notification). switch: the stand-in's text, None = missing."""
        with tempfile.TemporaryDirectory() as tmp:
            tmp = Path(tmp)
            (tmp / "bin").mkdir()
            for path, text in ((tmp / "bin/notify-send", 'printf "%s\\n" "$@" > "$LOG/told"'), (tmp / "nizho-apply-look", switch)):
                if text is not None:
                    path.write_text("#!/bin/bash\n" + text + "\n")
                    path.chmod(0o755)
            script = SCRIPT.read_text().replace("/usr/libexec/nizho-apply-look", str(tmp / "nizho-apply-look"))
            done = subprocess.run(["bash", "-c", script, "nizho-look-button", look], capture_output=True, timeout=30,
                                  env={"PATH": f"{tmp}/bin:/usr/bin:/bin", "LOG": str(tmp)})
            read = lambda name: (tmp / name).read_text().splitlines() if (tmp / name).exists() else None
            return done.returncode, read("asked"), read("told")

    def test_it_asks_the_switch_that_settings_uses_and_is_quiet(self):
        for look in ("light", "dark"):
            self.assertEqual(self.press(look, 'echo "$@" > "$LOG/asked"'), (0, [look], None))
        self.assertIn('"/usr/libexec/nizho-apply-look"', (ROOT / "nizho-shell/nizho-settings/src/main.rs").read_text())

    def test_a_switch_that_fails_or_is_missing_is_told(self):
        for switch in ("exit 1", "exit 2", "kill -9 $$", None):
            with self.subTest(switch):
                status, _, told = self.press("dark", switch)
                self.assertEqual(status, 1)
                self.assertEqual(told[-2], "Couldn't switch the look")

    def test_the_menu_starts_it_outside_plasmas_own_unit(self):
        """The switch starts Plasma again: whatever still runs in Plasma's unit is ended with it, halfway."""
        commands = (UI / "backend/Commands.qml").read_text()
        self.assertEqual(sorted(re.findall(r'run\("(\w+) /usr/libexec/nizho-look-button (\w+)"\)', commands)), [("cmd", "dark"), ("cmd", "light")])
        self.assertIn("function onWanted(name) { root.expanded = false; commands.switchLook(name) }", (UI / "main.qml").read_text())

    def test_it_is_in_the_image(self):
        image = (ROOT / "Containerfile").read_text()
        self.assertIn("COPY system/nizho-look-button /usr/libexec/nizho-look-button\n", image)
        self.assertRegex(image, r"chmod 755 [^\n]*/usr/libexec/nizho-look-button ")


if __name__ == "__main__":
    unittest.main()
