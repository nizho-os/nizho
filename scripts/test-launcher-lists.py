#!/usr/bin/env python3
"""The launcher's two lists: every setting it names is a page of Settings with that row, no word means two things, and
the programs it keeps out are known ones that the image does not need in the list."""
import pathlib
import re
import unittest

ROOT = pathlib.Path(__file__).resolve().parent.parent
UI = ROOT / "desktop/plasma-launcher/contents/ui"
SRC = ROOT / "nizho-shell/nizho-settings/src"
PAGES = re.findall(r'^    \{ name: "([^"]+)", (?:page: "([^"]+)"|opens: "([^"]+)")(?:, icon: "([^"]+)")?(?:, says: "[^"]+")?, words: "([^"]+)" \},?$',
                   (UI / "SettingsPages.js").read_text(), re.M)
HIDDEN = (UI / "HiddenApps.js").read_text()
# The name in Settings where it is not the one in the launcher.
ROW = {"Wi-Fi": None, "Light or dark": "Light", "Shortcuts": "Change a key"}


def words(text):
    return "".join(re.findall(r"[a-z0-9]+", text.lower()))


class Lists(unittest.TestCase):
    def test_every_line_is_read(self):
        self.assertEqual(len(PAGES), len(re.findall(r"^    \{ name:", (UI / "SettingsPages.js").read_text(), re.M)))
        self.assertGreater(len(PAGES), 35)

    def test_the_pages_exist(self):
        pages = set(re.findall(r'Page \{ name: "([^"]+)"', (SRC / "main.rs").read_text()))
        address = (SRC / "address.rs").read_text()
        parts = {("Privacy", p) for p in re.findall(r'"([a-z0-9]+)"', re.search(r"const PRIVACY[^=]*= \[(.*?)\]", address).group(1))}
        parts |= set(re.findall(r'Some\(\("([\w -]+)", "(\w+)"\)\)', address))
        self.assertIn(("Devices", "touchpad"), parts)
        for name, page, opens, _, _ in PAGES:
            with self.subTest(name):
                self.assertTrue(page or opens in ("desktop", "kcm_networkmanagement"))
                if page:
                    first, _, part = page.partition("/")
                    self.assertIn(first, pages)
                    self.assertTrue(not part or (first, part) in parts, page)

    def test_the_rows_have_these_names(self):
        said = "\n".join(p.read_text() for p in SRC.glob("*.rs"))
        for name, page, _, _, _ in PAGES:
            with self.subTest(name):
                if page and name != page:
                    self.assertTrue(f'"{ROW.get(name) or name}' in said, "no such row in Settings")

    def test_a_word_means_one_thing(self):
        seen = {}
        for name, _, _, _, said in PAGES:
            for word in {words(w) for w in said.split(",")} | {words(name)}:
                self.assertTrue(word, name)
                self.assertNotIn(word, seen, f"{word}: {name} and {seen.get(word)}")
                seen[word] = name

    def test_the_icons_are_there(self):
        for name, _, _, icon, _ in PAGES:
            if icon:
                self.assertTrue(list((ROOT / "desktop/nizho-icons").rglob(icon + ".*")), f"{name}: {icon}")

    def test_what_stays_in_the_list(self):
        hidden = re.findall(r'^    "([\w.-]+)": "', HIDDEN, re.M)
        self.assertIn("org.kde.ktnef", hidden)
        self.assertIn("systemsettings", hidden)
        self.assertEqual(len(hidden), len(set(hidden)))
        for app in hidden:
            self.assertNotRegex(app, r"^org\.nizho\.|^nizho-|\.desktop$")
        for app in ("org.kde.kmouth", "org.kde.discover", "org.kde.kleopatra", "org.kde.konsole", "org.kde.dolphin"):
            self.assertNotIn(app, hidden)


if __name__ == "__main__":
    unittest.main()
