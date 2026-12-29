#!/usr/bin/env python3
"""Text that comes from outside is drawn as plain text on the desktop, offline.

    python3 -I scripts/test-plain-text.py

An app chooses its own name, and a player, a network or a window its title. Qt's Text looks for markup by
itself unless it is told not to, so a name with <img src="http://..."> in it made the desktop ask that address
each time the launcher opened, and a name could hide the words that follow it. Every text that shows a value
of a model, and every tooltip, therefore says PlainText, or uses a label of ours that does.
"""
import re
import unittest
from pathlib import Path

DESKTOP = Path(__file__).resolve().parent.parent / "desktop"
PLAIN = "textFormat: Text.PlainText"
# Folders whose "Label" is our own one, which is plain.
OWN = {"plasma-quicksettings": "contents/ui/parts/Label.qml", "plasma-ribbon-common": "Label.qml"}
DRAWN = re.compile(r"\b(?:(\w+)\.)?(Text|Label|Heading|DescriptiveLabel)\s*\{")
OUTSIDE = re.compile(r"\btext:.*(\bmodel\.|\bmodelData\.|\bkuser\.|\.details\b)")


def block(text, start):
    """From the { at the start to its }."""
    depth = 0
    for i in range(start, len(text)):
        depth += (text[i] == "{") - (text[i] == "}")
        if depth == 0:
            return text[start:i + 1]
    return text[start:]


def files():
    return [p for p in sorted(DESKTOP.rglob("*.qml")) if not {"tests", "preview"} & set(p.parts)]


class PlainText(unittest.TestCase):
    def test_our_own_labels_are_plain(self):
        for folder, label in OWN.items():
            self.assertIn(PLAIN, (DESKTOP / folder / label).read_text(), folder)

    def test_a_value_of_a_model_is_plain(self):
        wrong, seen = [], 0
        for path in files():
            text = path.read_text()
            own = path.relative_to(DESKTOP).parts[0] in OWN or "import org.nizho.ribbon" in text
            for m in DRAWN.finditer(text):
                if own and m[2] == "Label" and not m[1]:
                    continue
                body = block(text, m.end() - 1)
                if OUTSIDE.search(body):
                    seen += 1
                    if PLAIN not in body:
                        wrong.append(f"{path.relative_to(DESKTOP)}:{text.count(chr(10), 0, m.start()) + 1}")
        self.assertGreater(seen, 5, "the search finds nothing any more")
        self.assertEqual(wrong, [])

    def test_a_tooltip_with_names_in_it_is_plain(self):
        wrong = [str(p.relative_to(DESKTOP)) for p in files()
                 if re.search(r'\btoolTipSubText: (?!""|i18n\("[^%"]*"\)$)', p.read_text(), re.M)
                 and "toolTipTextFormat: Text.PlainText" not in p.read_text()]
        self.assertEqual(wrong, [])

    def test_app_names_in_app_permissions_are_plain(self):
        # GTK shows an empty row for "A & B" when it takes the name for markup.
        text = (DESKTOP.parent / "nizho-shell/nizho-perms/src/main.rs").read_text()
        for row, title in (("row", "name"), ("header_row", "&app_name")):
            self.assertRegex(text, rf"\b{row}\.set_use_markup\(false\);[^\n]*\n\s*{row}\.set_title\({title}\);")


if __name__ == "__main__":
    unittest.main()
