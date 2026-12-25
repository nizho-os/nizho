#!/usr/bin/env python3
"""Check that every format the format wheel offers is one nizho-convert accepts.

The wheel (convert/wheel/main.cpp) keeps its own short list per kind of file so
it can draw instantly; this reads that list and asks nizho-convert about the same
files. Nothing is converted. Run: python3 scripts/test-wheel-formats.py
"""

from pathlib import Path
import re
import subprocess
import sys
import unittest

ROOT = Path(__file__).resolve().parent.parent
SOURCE = (ROOT / "convert" / "wheel" / "main.cpp").read_text()
CONVERT = ROOT / "convert" / "nizho-convert"


def cpp_list(name):
    m = re.search(r"static const QStringList %s\{([^}]*)\}" % name, SOURCE)
    return re.findall(r'"([^"]+)"', m.group(1))


def wheel_slots():
    """kind -> the slots formatsForFile() returns, in order."""
    slots = {}
    for kind, cond in (("image", "image.contains(ext)"), ("audio", "audio.contains(ext)"),
                       ("video", "video.contains(ext)"), ("pdf", 'ext == "pdf"'),
                       ("office", "office.contains(ext)"), ("text", "text.contains(ext)"),
                       ("other", "QFileInfo(path).isFile()")):
        m = re.search(re.escape(cond) + r"\)\s*out = \{([^}]*)\};", SOURCE)
        slots[kind] = re.findall(r'"([^"]+)"', m.group(1))
    return slots


def wheel_smaller_images():
    """The pictures the wheel offers "smaller picture" for: the ones formatsForFile() does not strip it from."""
    m = re.search(r'if \(ext != "png"(.*?)\)\s*out\.removeAll\(QStringLiteral\("smaller-image"\)\)', SOURCE, re.S)
    return {"png"} | set(re.findall(r'ext != "([^"]+)"', 'ext != "png"' + m.group(1)))


def targets(filename):
    out = subprocess.run([sys.executable, "-B", str(CONVERT), "--targets", filename],
                         capture_output=True, text=True, check=True).stdout
    return out.split()


class WheelFormatsTest(unittest.TestCase):
    def test_archives_offer_extract_and_nizho_convert_accepts_it(self):
        suffixes = re.findall(r'"([^"]+)"', re.search(r"static const QStringList suffixes\{([^}]*)\}", SOURCE).group(1))
        for s in suffixes:
            with self.subTest(suffix=s):
                self.assertIn("extract", targets(f"archive{s}"))
        self.assertIn('return {"extract"};', SOURCE)

    def test_every_wheel_slot_is_accepted_by_nizho_convert(self):
        exts = {"image": cpp_list("image"), "audio": cpp_list("audio"), "video": cpp_list("video"), "pdf": ["pdf"],
                "office": cpp_list("office"), "text": cpp_list("text"), "other": ["dat"]}
        for kind, slots in wheel_slots().items():
            for ext in exts[kind]:
                accepted = targets(f"file.{ext}")
                same = {"jpeg": "jpg", "tif": "tiff"}.get(ext, ext)
                for slot in slots:
                    if slot == same:
                        continue  # the wheel leaves out the format a file already is
                    if slot == "smaller-image" and ext not in wheel_smaller_images():
                        continue  # the wheel drops it for pictures that can't be made smaller
                    with self.subTest(kind=kind, ext=ext, slot=slot):
                        self.assertIn(slot, accepted)


class ZipTogetherTest(unittest.TestCase):
    def test_wheel_offers_zip_together_first_for_two_or_more_items(self):
        m = re.search(r"urls\.size\(\) >= 2\)(.*?)return common;", SOURCE, re.S)
        self.assertIsNotNone(m, "formatsFor() no longer has the two-or-more-items rule")
        self.assertIn('common.prepend(QStringLiteral("zip-all"))', m.group(1))

    def test_converter_runs_the_command_the_wheel_sends(self):
        text = CONVERT.read_text()
        self.assertIn('"zip-all"', text)
        self.assertIn("def zip_all(", text)
        # a request with fewer than two items is refused with the usage line, not run
        r = subprocess.run([sys.executable, "-B", str(CONVERT), "zip-all", "/nonexistent"],
                           capture_output=True, text=True)
        self.assertEqual(r.returncode, 2)


class SmallerPictureRuleTest(unittest.TestCase):
    def test_wheel_and_converter_agree_on_which_pictures_can_be_made_smaller(self):
        m = re.search(r"SMALLER_IMAGE = \{([^}]*)\}", CONVERT.read_text())
        converter = set(re.findall(r'"([^"]+)"', m.group(1)))
        self.assertEqual(wheel_smaller_images(), converter)


# The extension of each type in "Convert to > PDF" for office files. A type added to that menu needs a line here.
OFFICE_MENU = {
    "application/vnd.openxmlformats-officedocument.wordprocessingml.document": "docx",
    "application/msword": "doc",
    "application/vnd.oasis.opendocument.text": "odt",
    "application/rtf": "rtf",
    "text/rtf": "rtf",
    "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet": "xlsx",
    "application/vnd.ms-excel": "xls",
    "application/vnd.oasis.opendocument.spreadsheet": "ods",
    "application/vnd.openxmlformats-officedocument.presentationml.presentation": "pptx",
    "application/vnd.ms-powerpoint": "ppt",
    "application/vnd.oasis.opendocument.presentation": "odp",
}


def menu_types(name):
    text = (ROOT / "convert" / name).read_text()
    return re.search(r"^MimeType=(.*)$", text, re.M).group(1).strip(";").split(";")


def menu_actions(name):
    text = (ROOT / "convert" / name).read_text()
    return re.search(r"^Actions=(.*)$", text, re.M).group(1).strip(";").split(";")


class OfficeRightClickTest(unittest.TestCase):
    """The format wheel is in the right-click menu of every file the office "Convert to" menu is in."""

    def test_every_office_menu_type_has_the_format_wheel(self):
        office = menu_types("nizho-convert-office.desktop")
        self.assertEqual(set(office), set(OFFICE_MENU))
        wheel = menu_types("nizho-wheel-servicemenu.desktop")
        for mime in office:
            with self.subTest(mime=mime):
                self.assertIn(mime, wheel)

    def test_the_wheel_and_the_converter_give_those_files_a_pdf(self):
        self.assertEqual(set(cpp_list("office")), set(OFFICE_MENU.values()))
        self.assertIn("pdf", wheel_slots()["office"])
        for ext in set(OFFICE_MENU.values()):
            with self.subTest(ext=ext):
                self.assertIn("pdf", targets(f"file.{ext}"))

    def test_the_edit_wheel_is_not_listed_for_office_types(self):
        # (.rtf is also a kind of plain text, so the text/plain line still brings the text editor to it.)
        edit = menu_types("nizho-wheel-edit-servicemenu.desktop")
        for mime in OFFICE_MENU:
            with self.subTest(mime=mime):
                self.assertNotIn(mime, edit)

    def test_each_wheel_menu_file_has_its_own_entry_only(self):
        self.assertEqual(menu_actions("nizho-wheel-servicemenu.desktop"), ["wheel"])
        self.assertEqual(menu_actions("nizho-wheel-edit-servicemenu.desktop"), ["wheel_edit"])

    def test_the_image_and_the_rpm_install_both_wheel_menu_files(self):
        for where in ("Containerfile", "convert/packaging/nizho-convert.spec"):
            text = (ROOT / where).read_text()
            for name in ("nizho-wheel-servicemenu.desktop", "nizho-wheel-edit-servicemenu.desktop"):
                with self.subTest(where=where, name=name):
                    self.assertRegex(text, r"(?m)^(COPY|install -Dm644) convert/%s " % re.escape(name))


# Kinds of the listed office types (by the shared MIME database) that nizho-convert does not accept. The menus
# match by that inheritance, so each has to be excluded by name.
NOT_CONVERTED = {
    "application/vnd.ms-word.document.macroEnabled.12": "docm",
    "application/msword-template": "dot",
    "application/vnd.ms-excel.sheet.macroEnabled.12": "xlsm",
    "application/vnd.ms-excel.sheet.binary.macroEnabled.12": "xlsb",
    "application/vnd.ms-excel.addin.macroEnabled.12": "xlam",
    "application/vnd.ms-powerpoint.presentation.macroEnabled.12": "pptm",
}


def excluded_types(name):
    text = (ROOT / "convert" / name).read_text()
    m = re.search(r"^ExcludeServiceTypes=(.*)$", text, re.M)
    return set(m.group(1).split(",")) if m else set()   # KIO splits this key at commas, not at ";"


class NotConvertedTest(unittest.TestCase):
    def test_no_pdf_is_offered_for_macro_files_and_templates(self):
        for menu in ("nizho-convert-office.desktop", "nizho-wheel-servicemenu.desktop"):
            for mime, ext in NOT_CONVERTED.items():
                with self.subTest(menu=menu, ext=ext):
                    self.assertNotIn("pdf", targets(f"file.{ext}"))
                    self.assertIn(mime, excluded_types(menu))

    def test_the_list_covers_every_kind_of_a_listed_type(self):
        database = Path("/usr/share/mime/packages/freedesktop.org.xml")
        if not database.is_file():
            self.skipTest("no shared MIME database here")
        import xml.etree.ElementTree as ET
        ns = "{http://www.freedesktop.org/standards/shared-mime-info}"
        parents = {t.get("type"): [s.get("type") for s in t.findall(ns + "sub-class-of")]
                   for t in ET.parse(database).getroot()}

        def is_office(mime):
            return any(p in OFFICE_MENU or is_office(p) for p in parents.get(mime, []))

        kinds = {mime for mime in parents if mime not in OFFICE_MENU and is_office(mime)}
        self.assertLessEqual(kinds, set(NOT_CONVERTED))


class RichTextTest(unittest.TestCase):
    """.rtf is a kind of plain text to the desktop; it is an office document to nizho-convert."""

    def test_the_plain_text_menus_leave_rtf_alone(self):
        for menu in ("nizho-convert-text.desktop", "nizho-wheel-edit-servicemenu.desktop"):
            with self.subTest(menu=menu):
                self.assertLessEqual({"application/rtf", "text/rtf"}, excluded_types(menu))

    def test_the_office_menu_and_the_format_wheel_still_take_rtf(self):
        for menu in ("nizho-convert-office.desktop", "nizho-wheel-servicemenu.desktop"):
            with self.subTest(menu=menu):
                self.assertFalse({"application/rtf", "text/rtf"} & excluded_types(menu))

    def test_the_edit_wheel_does_not_open_rtf_in_the_text_editor(self):
        body = re.search(r"static QStringList toolsForFile\(.*?\n}\n", SOURCE, re.S).group(0)
        self.assertRegex(body, r'ext != QLatin1String\("rtf"\) && [^\n]*"text/plain"[^\n]*\n(\s*//[^\n]*\n)*\s*out = \{"open-editor"\};')


class EditToolsTest(unittest.TestCase):
    """Every edit the edit wheel can show has a name on the ring and something that runs it."""

    def tools(self):
        body = re.search(r"static QStringList toolsForFile\(.*?\n}\n", SOURCE, re.S).group(0)
        lists = re.findall(r"out = \{([^}]*)\}", body)
        found = {t for l in lists for t in re.findall(r'"([^"]+)"', l)}
        found |= set(re.findall(r'multi << QStringLiteral\("([^"]+)"\)', re.search(r"QStringList toolsFor\(.*?\n    }\n", SOURCE, re.S).group(0)))
        return found

    def test_every_tool_has_a_label(self):
        qml = (ROOT / "convert" / "wheel" / "Wheel.qml").read_text()
        names = re.search(r"readonly property var names: \(\{(.*?)\}\)", qml, re.S).group(1)
        for tool in self.tools():
            with self.subTest(tool=tool):
                self.assertRegex(names, r'(^|[\s,{])"?%s"?:' % re.escape(tool))

    def test_every_tool_is_run_by_something(self):
        run = re.search(r"Q_INVOKABLE void runTool\(.*?\n    }\n", SOURCE, re.S).group(0)
        windowed = set(re.findall(r'"([^"]+)"', re.search(r"windowed\{([^}]*)\}", run).group(1)))
        handled = windowed | set(re.findall(r'tool == QLatin1String\("([^"]+)"\)', run))
        qml = (ROOT / "convert" / "wheel" / "Wheel.qml").read_text()
        for tool in self.tools():
            with self.subTest(tool=tool):
                # "smaller" opens the level ring in the QML, which then converts.
                self.assertTrue(tool in handled or (tool in ("smaller", "resize") and f'formats[i] === "{tool}"' in qml), tool)

    def test_edit_window_knows_every_windowed_tool(self):
        run = re.search(r"Q_INVOKABLE void runTool\(.*?\n    }\n", SOURCE, re.S).group(0)
        windowed = set(re.findall(r'"([^"]+)"', re.search(r"windowed\{([^}]*)\}", run).group(1))) | {"split"}
        edit = (ROOT / "convert" / "edit" / "main.cpp").read_text()
        accepted = set(re.findall(r'"([^"]+)"', re.search(r"static const QStringList tools\{([^}]*)\}", edit).group(1)))
        self.assertLessEqual(windowed, accepted)


if __name__ == "__main__":
    unittest.main()
