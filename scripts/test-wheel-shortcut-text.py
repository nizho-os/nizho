#!/usr/bin/env python3
"""The two wheel shortcuts open a ring that waits for a file to be dragged onto it; they do not know what is
selected in the file manager. The shortcuts page and docs/SHORTCUTS.md must say so.

    python3 -I scripts/test-wheel-shortcut-text.py
"""
import re
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent


class WheelShortcutText(unittest.TestCase):
    def check(self, rows):
        self.assertEqual(sorted(rows), ["C", "E"])
        for key, text in rows.items():
            self.assertNotIn("selected", text.lower(), key)
            self.assertIn("drag a file onto", text, key)

    def test_the_shortcuts_page(self):
        page = (ROOT / "nizho-shell/nizho-hotkeys/src/main.rs").read_text()
        self.check(dict(re.findall(r'\("Meta \+ Alt \+ ([CE])",\s*"([^"]+)"\)', page)))

    def test_the_shortcuts_doc(self):
        doc = (ROOT / "docs/SHORTCUTS.md").read_text()
        self.check(dict(re.findall(r"^\| Meta \+ Alt \+ ([CE]) \| ([^|]+) \|", doc, re.M)))

    def test_the_empty_ring_asks_for_a_dragged_file(self):
        self.assertIn("Move the file you are dragging over the wheel", (ROOT / "convert/wheel/Wheel.qml").read_text())


if __name__ == "__main__":
    unittest.main()
