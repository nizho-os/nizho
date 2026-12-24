#!/usr/bin/env python3
"""The plain app names: right group, translations and actions untouched, running twice changes nothing more."""
import importlib.util
import pathlib
import subprocess
import sys
import tempfile
import unittest

ROOT = pathlib.Path(__file__).resolve().parent.parent
SCRIPT = ROOT / "desktop/app-names/plain-names.py"
spec = importlib.util.spec_from_file_location("plain_names", SCRIPT)
plain = importlib.util.module_from_spec(spec)
spec.loader.exec_module(plain)

DOLPHIN = """[Desktop Entry]
Name=Dolphin
Name[ta]=டால்பின்
Name[en_GB]=Dolphin
Exec=dolphin %u
GenericName=File Manager
GenericName[en_GB]=File Manager
Keywords=files;samba;
Keywords[ta]=கோப்பு;
GenericName[ta]=கோப்பு மேலாளர்
Actions=new-window;

[Desktop Action new-window]
Name=Open a New Window
"""


class PlainNames(unittest.TestCase):
    def test_names_change_only_in_the_entry(self):
        out = plain.renamed(DOLPHIN, "Files", "Dolphin")
        self.assertIn("\nName=Files\nGenericName=Dolphin\n", out)
        self.assertNotIn("GenericName=File Manager", out)
        self.assertIn("Name[ta]=டால்பின்", out)
        self.assertIn("GenericName[ta]=கோப்பு மேலாளர்", out)
        self.assertIn("[Desktop Action new-window]\nName=Open a New Window", out)

    def test_the_kind_of_app_can_still_be_searched(self):
        self.assertIn("\nKeywords=files;samba;File;Manager;\nKeywords[ta]=கோப்பு;\n", plain.renamed(DOLPHIN, "Files", "Dolphin"))
        none = "[Desktop Entry]\nName=Ark\nGenericName=Archiving Tool\nExec=ark\n"
        self.assertIn("Keywords=Archiving;Tool;\n", plain.renamed(none, "Archives", "Ark"))
        self.assertNotIn("Keywords", plain.renamed("[Desktop Entry]\nName=Ark\nExec=ark\n", "Archives", "Ark"))

    def test_british_english_gets_the_plain_names(self):
        self.assertNotIn("[en_GB]", plain.renamed(DOLPHIN, "Files", "Dolphin"))

    def test_twice_is_the_same_as_once(self):
        once = plain.renamed(DOLPHIN, "Files", "Dolphin")
        self.assertEqual(once, plain.renamed(once, "Files", "Dolphin"))

    def test_a_wrong_folder_stops_the_build(self):
        with tempfile.TemporaryDirectory() as empty:
            self.assertNotEqual(subprocess.run([sys.executable, SCRIPT, empty], capture_output=True).returncode, 0)

    def test_no_two_apps_share_a_name(self):
        names = [name for name, _ in plain.NAMES.values()]
        self.assertEqual(len(names), len(set(names)))


if __name__ == "__main__":
    unittest.main()
