#!/usr/bin/env python3
"""The plain app names: right group, translations and actions untouched, running twice changes nothing more."""
import importlib.util
import pathlib
import re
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

    def test_the_launcher_list_gets_the_own_name_not_a_sentence(self):
        # Plasma hands the launcher's list Comment=, and GenericName= only where there is no comment.
        kcalc = ("[Desktop Entry]\nName=KCalc\nGenericName=Scientific Calculator\n"
                 "Comment=Calculator which offers many mathematical functions\nComment[en_GB]=Calculator\nComment[ta]=கணிப்பான்\nExec=kcalc\n"
                 "\n[Desktop Action a]\nName=A\nComment=stays\n")
        out = plain.renamed(kcalc, "Calculator", "KCalc")
        self.assertIn("\nName=Calculator\nGenericName=KCalc\nComment=KCalc\n", out)
        self.assertNotIn("mathematical", out)
        self.assertNotIn("Comment[en_GB]", out)
        self.assertIn("Comment[ta]=கணிப்பான்", out)
        self.assertIn("[Desktop Action a]\nName=A\nComment=stays\n", out)
        self.assertEqual(out, plain.renamed(out, "Calculator", "KCalc"))
        # no comment at all: Contacts showed "KAddressBook" before too
        self.assertIn("GenericName=Ark\nComment=Ark\n", plain.renamed("[Desktop Entry]\nName=Ark\nExec=ark\n", "Archives", "Ark"))

    def test_a_few_more_apps_get_the_short_line_of_the_approved_launcher(self):
        writer = "[Desktop Entry]\nName=LibreOffice Writer\nGenericName=Word Processor\nComment=Create and edit text and graphics in letters, reports, documents and Web pages.\nComment[en]=Create and edit text\nComment[de]=Texte\nExec=x\n"
        out = plain.said(writer, plain.SAYS["libreoffice-writer"])
        self.assertIn("Name=LibreOffice Writer\nGenericName=Word Processor\nComment=Letters and reports\n", out)
        self.assertEqual(out, plain.said(out, plain.SAYS["libreoffice-writer"]))
        self.assertNotIn("Comment[en]", out)
        self.assertIn("Comment[de]=Texte", out)
        with tempfile.TemporaryDirectory() as folder:
            for app in ("org.kde.dolphin", "org.kde.konsole", "org.kde.kcalc", "org.mozilla.firefox"):
                pathlib.Path(folder, app + ".desktop").write_text("[Desktop Entry]\nName=X\nComment=A long sentence about it\nExec=x\n")
            subprocess.run([sys.executable, SCRIPT, folder], check=True, capture_output=True)
            self.assertIn("\nComment=Web browser\n", pathlib.Path(folder, "org.mozilla.firefox.desktop").read_text())
            self.assertIn("\nComment=Dolphin\n", pathlib.Path(folder, "org.kde.dolphin.desktop").read_text())

    def test_every_line_under_a_name_is_short_enough_for_one_column(self):
        # The list's column is about 230 px for this line at the usual text size: 30 letters fit, with room.
        for line in [own for _, own in plain.NAMES.values()] + list(plain.SAYS.values()) + [
                re.search(r"^Comment=(.*)$", (ROOT / "desktop/desktop-files" / f).read_text(), re.M)[1]
                for f in ("org.nizho.perms.desktop", "org.nizho.bluetooth.desktop")]:
            self.assertLessEqual(len(line), 24, line)

    def test_no_two_apps_share_a_name(self):
        names = [name for name, _ in plain.NAMES.values()]
        self.assertEqual(len(names), len(set(names)))


if __name__ == "__main__":
    unittest.main()
