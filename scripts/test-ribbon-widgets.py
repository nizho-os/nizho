#!/usr/bin/env python3
"""The Ribbon widget packages (desktop/plasma-widget-*), the shared data layer (plasma-widgets-common) and the
Ribbon look (plasma-ribbon-common): what the image installs, what they import and what they say. No display."""
import json
import os
import re
import subprocess
import tempfile
import unittest
import xml.etree.ElementTree as ET
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
DESKTOP = ROOT / "desktop"
DATA = DESKTOP / "plasma-widgets-common"
LOOK = DESKTOP / "plasma-ribbon-common"
# Widget kind: the sizes its settings offer (the approved sizes).
KINDS = {"clock": "SM", "analog": "SL", "calendar": "SML", "world": "SM", "battery": "SM", "power": "SM",
         "toggles": "SM", "timer": "SM", "media": "SM", "privacy": "SM"}


def sources():
    folders = [DATA, LOOK] + [DESKTOP / ("plasma-widget-" + k) for k in KINDS]
    return [p for f in folders for p in sorted(f.rglob("*")) if p.is_file()]


class RibbonWidgetPackages(unittest.TestCase):
    def test_metadata_and_containerfile_copy(self):
        text = (ROOT / "Containerfile").read_text()
        for kind in KINDS:
            meta = json.loads((DESKTOP / ("plasma-widget-" + kind) / "metadata.json").read_text())
            self.assertEqual(meta["KPlugin"]["Id"], "org.nizho.widget." + kind)
            self.assertEqual(meta["KPlugin"]["License"], "GPL-3.0-or-later")
            self.assertEqual(meta["X-Plasma-API-Minimum-Version"], "6.0")
            self.assertIn("COPY desktop/plasma-widget-%s /usr/share/plasma/plasmoids/org.nizho.widget.%s\n"
                          % (kind, kind), text)

    def test_every_module_file_is_listed_and_installed(self):
        text = (ROOT / "Containerfile").read_text()
        for folder, module in ((DATA, "widgets"), (LOOK, "ribbon")):
            qmldir = (folder / "qmldir").read_text()
            self.assertTrue(qmldir.startswith("module org.nizho.%s\n" % module))
            dest = "/usr/lib64/qt6/qml/org/nizho/%s/" % module
            lines = [l for l in text.splitlines() if l.startswith("COPY ") and l.endswith(" " + dest)]
            self.assertEqual(len(lines), 1, module)
            for f in sorted(folder.iterdir()):
                self.assertIn(" desktop/%s/%s " % (folder.name, f.name), lines[0])
                if f.suffix in (".qml", ".js"):
                    self.assertRegex(qmldir, r"(?m)^(singleton )?%s 1\.0 %s$" % (f.stem, re.escape(f.name)))

    def test_what_the_widgets_use_of_plasma_is_checked_by_the_image_build(self):
        # The data layer lists each name it reads (// plasma-api:) and the image build compares them with Plasma's
        # own modules, so everything of Plasma's that can change is read there and nowhere else.
        self.assertIn("--backend /usr/lib64/qt6/qml/org/nizho/widgets", (ROOT / "Containerfile").read_text())
        basic = {"org.kde.plasma.plasmoid", "org.kde.plasma.core", "org.kde.plasma.configuration", "org.kde.kirigami", "org.kde.kcmutils"}
        for path in sources():
            if path.suffix != ".qml":
                continue
            text = path.read_text()
            for mod in set(re.findall(r"(?m)^\s*import\s+(org\.kde\.[\w.]+)", text)) - basic:
                where = str(path.relative_to(ROOT))
                self.assertEqual(path.parent, DATA, where + " imports " + mod)
                if path.name != "RunCommand.qml":   # its module is tried by every bar widget
                    self.assertRegex(text, r"plasma-api[a-z-]*: %s " % re.escape(mod), where)

    def test_names_and_icons_in_plasmas_list(self):
        # Plasma ships its own Calendar, Analog Clock, World Clock and Timer: ours say which look they are.
        want = {"clock": "Clock", "analog": "Ribbon analog clock", "calendar": "Ribbon calendar", "world": "Ribbon world clock",
                "battery": "Battery", "power": "Power mode", "toggles": "Quick toggles", "timer": "Ribbon timer",
                "media": "Media", "privacy": "Privacy"}
        for kind, name in want.items():
            plugin = json.loads((DESKTOP / ("plasma-widget-" + kind) / "metadata.json").read_text())["KPlugin"]
            self.assertEqual((plugin["Name"], plugin["Icon"]), (name, "nizho-widget-" + kind))
            # On the desktop, and in the notice after removing one, it has the name of the "Add widgets" panel.
            if name.startswith("Ribbon "):
                plain = name[len("Ribbon "):].capitalize()
                main = (DESKTOP / ("plasma-widget-" + kind) / "contents/ui/main.qml").read_text()
                self.assertIn('Plasmoid.title: i18n("%s")' % plain, main)
                self.assertIn('msg("%s")' % plain, (DESKTOP / "plasma-desktop-edit/Catalog.js").read_text())
            icon = ET.parse(DESKTOP / "nizho-icons/scalable/apps" / (plugin["Icon"] + ".svg")).getroot()
            self.assertEqual(icon.get("viewBox"), "0 0 256 256")

    def test_settings_offer_the_approved_sizes_and_default_to_small(self):
        ns = {"k": "http://www.kde.org/standards/kcfg/1.0"}
        for kind, sizes in KINDS.items():
            base = DESKTOP / ("plasma-widget-" + kind) / "contents"
            entry = ET.parse(base / "config/main.xml").getroot().find(".//k:entry[@name='size']", ns)
            self.assertEqual(entry.find("k:default", ns).text, "S", kind)
            page = (base / "ui/configGeneral.qml").read_text()
            self.assertEqual("".join(re.findall(r'value: "([SML])"', page)), sizes, kind)
            self.assertIn("configGeneral.qml", (base / "config/config.qml").read_text())

    def test_nothing_is_fetched_and_no_word_claims_what_cannot_be_shown(self):
        banned = re.compile(r"XMLHttpRequest|\bfetch\(|\b(secure|private|protected)\b|\bNothing\b|\bGlyph\b|\u2014", re.I)
        for path in sources():
            for n, line in enumerate(path.read_text().splitlines(), 1):
                code = line.split("//")[0] if path.suffix in (".qml", ".js") else line
                # Plasma's private QML modules are named "private" in their import path.
                code = re.sub(r"org\.kde\.plasma\.private\.[\w.]+", "", code)
                self.assertIsNone(banned.search(code), "%s:%d %s" % (path.relative_to(ROOT), n, line))

    def test_dates_are_in_the_language_of_the_desktop(self):
        # Qt.formatDate and Qt.formatTime with a pattern always give English words.
        for f in sorted((ROOT / "desktop").glob("plasma-widget*/**/*.qml")) + sorted((ROOT / "desktop/plasma-ribbon-common").glob("*.qml")):
            for line in f.read_text().splitlines():
                self.assertNotRegex(line, r'^[^/]*Qt\.format(Date|Time)\([^"]*"[^"]*(ddd|MMM|AP|ap)', f)

    def test_the_timers_offer_the_same_lengths(self):
        lengths = [re.findall(r"\[(\d+(?:, \d+){3})\]", (ROOT / f).read_text())
                   for f in ("desktop/plasma-ribbon-common/TimerView.qml", "desktop/nizho-crest/qml/looks/nizho/TimerPage.qml")]
        self.assertEqual(lengths, [["5, 15, 25, 50"]] * 2)

    def test_colours_are_solid_tokens(self):
        for path in sources():
            if path.suffix == ".qml":
                text = path.read_text()
                self.assertNotRegex(text, r'"#[0-9A-Fa-f]{3,8}"', path.name)
                self.assertNotRegex(text, r"(?m)^\s*(opacity|layer\.effect)\s*:", path.name)


# Stand-ins for KDE's kreadconfig6 and kwriteconfig6: one file for each key, and a list of what was written.
READ = """#!/bin/sh
f=; for a; do case "$a" in --*) ;; *) f="$f.$a" ;; esac; done
cat "$STORE/k$f" 2>/dev/null
exit 0
"""
WRITE = """#!/bin/sh
f=; for a; do case "$a" in --*) ;; *) last=$a; prev=$f; f="$f.$a" ;; esac; done
printf '%s' "$last" > "$STORE/k$prev"; echo "$prev" >> "$STORE/written"
"""


class NightLightKeepsTheHours(unittest.TestCase):
    """The commands of NightLightData.qml, run with stand-ins for KDE's tools."""

    def command(self, name):
        text = (ROOT / "desktop/plasma-widgets-common/NightLightData.qml").read_text()
        part = re.search(r"readonly property string " + name + r":(.*?)(?=\n    readonly|\n\n)", text, re.S).group(1)
        return "".join(json.loads(p) for p in re.findall(r'"(?:[^"\\]|\\.)*"', part))

    def run_on(self, had):
        with tempfile.TemporaryDirectory() as d:
            for name, body in (("kreadconfig6", READ), ("kwriteconfig6", WRITE)):
                Path(d, name).write_text(body)
                Path(d, name).chmod(0o755)
            for key, value in had.items():
                Path(d, "k." + key).write_text(value)
            command = self.command("onCommand")
            self.assertNotIn("'", command)   # it is given to sh -c between these marks
            subprocess.run(["sh", "-c", command], check=True, env={"PATH": d + os.pathsep + os.environ["PATH"], "STORE": d})
            now = {p.name[2:]: p.read_text() for p in Path(d).glob("k.*")}
            return now, set(Path(d, "written").read_text().split())

    def test_the_first_time_sets_hours_that_need_no_location(self):
        now, _ = self.run_on({})
        self.assertEqual(now, {"knighttimerc.General.Source": "Times", "knighttimerc.Times.SunsetStart": "20:00:00",
                               "knighttimerc.Times.SunriseStart": "06:00:00", "kwinrc.NightColor.Mode": "DarkLight",
                               "kwinrc.NightColor.Active": "true"})

    def test_what_a_person_set_stays(self):
        own = {"own hours": {"knighttimerc.General.Source": "Times", "knighttimerc.Times.SunsetStart": "22:30:00",
                             "knighttimerc.Times.SunriseStart": "07:15:00", "kwinrc.NightColor.Mode": "DarkLight"},
               "all day": {"knighttimerc.General.Source": "Times", "kwinrc.NightColor.Mode": "Constant"},
               "a place": {"knighttimerc.General.Source": "Location", "kwinrc.NightColor.Mode": "DarkLight"},
               # Plasma leaves its own default, the sunset at the place, out of the file.
               "a place typed in": {"knighttimerc.Location.Automatic": "false", "kwinrc.NightColor.Mode": "DarkLight"},
               "Plasma's own way": {"kwinrc.NightColor.Active": "false", "kwinrc.NightColor.Mode": "DarkLight"}}
        for what, had in own.items():
            with self.subTest(what):
                now, written = self.run_on(had)
                self.assertEqual(now, {**had, "kwinrc.NightColor.Active": "true"})
                self.assertEqual(written, {".kwinrc.NightColor.Active"})

    def test_turning_off_changes_only_the_switch(self):
        self.assertEqual(self.command("offCommand").count("kwriteconfig6"), 1)
        self.assertIn("--key Active false", self.command("offCommand"))


if __name__ == "__main__":
    unittest.main()
