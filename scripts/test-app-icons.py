#!/usr/bin/env python3
"""Nizho's app icons: each has its drawing for large and for small sizes, and none takes the place of others by its name.

An icon theme that lacks "a-b-c" looks for "a-b" and then "a" in itself before it asks Breeze. So a name that is the
beginning of Breeze's own names must not be drawn here: "preferences-system" turned the Bluetooth, network, clock and
user icons into its cog (tried with Qt 6.11 and KDE Frameworks 6.28 on 30 December 2026).
"""
import pathlib
import unittest
import xml.etree.ElementTree as ET

ROOT = pathlib.Path(__file__).resolve().parent.parent / "desktop"
SETS = [ROOT / "nizho-icons", ROOT / "nizho-icons-light"]
# The names that the programs of the image give in their .desktop files.
APPS = """akregator filelight firewall-config help-browser hwinfo kamoso kfind kmahjongg kmenuedit kolourpaint kontact kpat
krdc ktorrent kwalletmanager org.gnome.DiskUtility org.kde.neochat org.kde.qrca preferences-desktop-emoticons skanpage
system-config-language""".split()
BEGINNINGS = ["preferences", "preferences-system", "preferences-desktop", "system", "system-software", "utilities", "applications",
              "accessories", "network", "help", "internet", "office", "multimedia", "folder", "user"]


class AppIcons(unittest.TestCase):
    def test_every_app_has_both_drawings(self):
        for app in APPS:
            for size in ("scalable", "small"):
                self.assertTrue((SETS[0] / size / "apps" / f"{app}.svg").is_file(), f"{size} {app}")

    def test_the_light_set_only_replaces(self):
        for size in ("scalable", "small"):
            for file in (SETS[1] / size / "apps").iterdir():
                self.assertTrue((SETS[0] / size / "apps" / file.name).exists(), file)

    def test_the_files_are_plain_drawings(self):
        for folder in SETS:
            for app in APPS:
                for file in folder.glob(f"*/apps/{app}.svg"):
                    root = ET.parse(file).getroot()
                    w, h = map(float, root.get("viewBox").split()[2:])
                    self.assertEqual(w, h, file)
                    for part in root.iter():
                        name = part.tag.split("}")[-1]
                        self.assertNotIn(name, ("script", "image", "foreignObject", "text", "style"), file)
                        for key, value in part.attrib.items():
                            self.assertTrue(not key.endswith("href") or value.startswith("#"), file)

    def test_no_name_covers_other_icons(self):
        for folder in SETS:
            for file in folder.rglob("*.svg"):
                self.assertNotIn(file.stem, BEGINNINGS, file)


if __name__ == "__main__":
    unittest.main()
