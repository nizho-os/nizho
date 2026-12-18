#!/usr/bin/env python3
"""Checks the Dot style: colour schemes (same layout as their sources, no green, red only on focus, plain
grey), the Nizho Dot font, and the desktop clock widget's wiring."""
import configparser
import json
import os
import pathlib
import re
import subprocess
import sys
import tempfile
import unittest
import xml.etree.ElementTree as ET

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
ROOT_PATH = pathlib.Path(ROOT)
PAIRS = {"NizhoDot": "Nizho", "NizhoDotLight": "NizhoLight"}
GREEN, RED = "77,180,145", "215,25,33"
MARK = {"NizhoDot": "240,90,36", "NizhoDotLight": "240,90,36"}
SEMANTIC = {"ForegroundNegative", "ForegroundNeutral", "ForegroundPositive"}
RGB = re.compile(r"^\d{1,3},\d{1,3},\d{1,3}$")


def load(name):
    cp = configparser.ConfigParser(interpolation=None)
    cp.optionxform = str
    with open(os.path.join(ROOT, "desktop", name + ".colors")) as f:
        cp.read_file(f)
    return cp


class DotSchemes(unittest.TestCase):
    def test_same_sections_and_keys_as_source(self):
        for dot, src in PAIRS.items():
            a, b = load(dot), load(src)
            self.assertEqual(a.sections(), b.sections(), dot)
            for sec in b.sections():
                self.assertEqual(list(a[sec]), list(b[sec]), (dot, sec))

    def test_no_green(self):
        for dot in PAIRS:
            for sec in load(dot).sections():
                for k, v in load(dot)[sec].items():
                    self.assertNotEqual(v, GREEN, (dot, sec, k))

    def test_mark_only_on_decoration_focus_and_no_old_red(self):
        for dot in PAIRS:
            cp = load(dot)
            for sec in cp.sections():
                for k, v in cp[sec].items():
                    self.assertNotEqual(v, RED, (dot, sec, k))
                    if v == MARK[dot]:
                        self.assertEqual(k, "DecorationFocus", (dot, sec, k))

    def test_everything_else_is_grey(self):
        for dot in PAIRS:
            cp = load(dot)
            for sec in cp.sections():
                for k, v in cp[sec].items():
                    if not RGB.match(v) or k in SEMANTIC or v == MARK[dot]:
                        continue
                    r, g, b = (int(x) for x in v.split(","))
                    self.assertLessEqual(abs(r - g), 6, (dot, sec, k, v))
                    self.assertLessEqual(abs(g - b), 6, (dot, sec, k, v))


try:
    from fontTools.ttLib import TTFont
except ImportError:
    TTFont = None


class DotFont(unittest.TestCase):
    @unittest.skipIf(TTFont is None, "fontTools is not installed")
    def test_the_clock_font_is_a_static_font_named_nizho_dot(self):
        font = TTFont(os.path.join(ROOT, "desktop", "fonts", "doto", "NizhoDot.ttf"))
        self.assertEqual(font["name"].getDebugName(1), "Nizho Dot")
        self.assertNotIn("fvar", font)




class DotCrispLint(unittest.TestCase):
    """No smudge: nothing in the Dot widgets may scale, blur, fade or resample pixels. ALLOWED lists the few
    places that need one of these, each with its reason."""
    ROOT = pathlib.Path(ROOT)
    ALLOWED = {
        ("DotFrame.qml", "scale"): "whole-number scale only: its expression must use Math.floor (checked below)",
        ("DotLabel.qml", "scale"): "device-pixel canvas: the scale is exactly 1 / devicePixelRatio (checked below)",
        ("DotIcon.qml", "scale"): "device-pixel canvas: the scale is exactly 1 / devicePixelRatio (checked below)",
    }
    # Bare `Text {` blocks that are not labels yet. Each goes when its widget is redone.
    BARE_TEXT = {
        "DotPill.qml": "Geist 13 px control label; the toggles are redone in a later step",
        "DotCircle.qml": "Geist 13 px control label; the toggles are redone in a later step",
        "DotLabel.qml": "the fallback for characters DotFont has no cells for (for example Tamil)",
        "plasma-dot-date/contents/ui/main.qml": "serif day number; the date tile is redone in a later step",
        "plasma-dot-powermode/contents/ui/main.qml": "Nizho Dot mode name; replaced by the dot columns in step 9",
    }
    RULES = {
        "scale": re.compile(r"(?<![\w.])scale\s*:"),
        "MultiEffect": re.compile(r"\bMultiEffect\b|\bShaderEffect\b|\bGaussianBlur\b|\bDropShadow\b"),
        "layer": re.compile(r"\blayer\.(enabled|effect)\b"),
        "Image": re.compile(r"\bImage\s*\{|\bQtQuick\.Effects\b"),
    }

    @classmethod
    def files(cls):
        return sorted(p for pat in ("plasma-dot*/**/*.qml",) for p in (cls.ROOT / "desktop").glob(pat))

    @staticmethod
    def text_blocks(text):
        """Bodies of every `Text { ... }` block, braces matched."""
        for m in re.finditer(r"\bText\s*\{", text):
            depth, i = 1, m.end()
            while depth and i < len(text):
                depth += {"{": 1, "}": -1}.get(text[i], 0)
                i += 1
            yield text[m.end():i]

    def test_no_scaling_blur_layers_or_images(self):
        self.assertTrue(self.files())
        for qml in self.files():
            text = qml.read_text()
            for name, rx in self.RULES.items():
                if rx.search(text):
                    self.assertIn((qml.name, name), self.ALLOWED, f"{qml.name} uses {name}")

    def test_device_pixel_canvases_scale_by_exactly_one_over_dpr(self):
        for name in ("DotLabel.qml", "DotIcon.qml"):
            text = (self.ROOT / "desktop/plasma-dot-common" / name).read_text()
            self.assertRegex(text, r"scale: 1 / (label\.dpr|Screen\.devicePixelRatio)\n", name)
            self.assertIn("transformOrigin: Item.TopLeft", text, name)

    def test_the_frame_scale_is_a_whole_number(self):
        frame = (self.ROOT / "desktop/plasma-dot-common/DotFrame.qml").read_text()
        self.assertRegex(frame, r"readonly property int s: Math\.max\(1, Math\.floor\(")
        self.assertIn("scale: frame.s", frame)

    def test_allow_list_entries_are_still_needed_and_explained(self):
        for (fname, rule), why in self.ALLOWED.items():
            self.assertTrue(why)
            hits = [q for q in self.files() if q.name == fname and self.RULES[rule].search(q.read_text())]
            self.assertTrue(hits, f"{fname}/{rule} is allowed but no longer used: remove it")

    def test_text_has_no_opacity_and_no_fractional_letter_spacing(self):
        for qml in self.files():
            text = qml.read_text()
            for body in self.text_blocks(text):
                self.assertNotRegex(body, r"\bopacity\s*:", qml.name)
            for m in re.finditer(r"letterSpacing\s*:\s*([^\n]+)", text):
                self.assertRegex(m.group(1).strip(), r"^-?\d+$", qml.name)

    def test_no_bare_text_outside_the_allow_list(self):
        for qml in self.files():
            rel = qml.name if qml.parent.name == "plasma-dot-common" else str(qml.relative_to(self.ROOT / "desktop"))
            if list(self.text_blocks(qml.read_text())):
                self.assertIn(rel, self.BARE_TEXT, f"{rel} has a bare Text; use DotLabel")
            else:
                self.assertNotIn(rel, self.BARE_TEXT, f"{rel} no longer needs its allow-list entry")

    def test_departure_mono_text_uses_full_hinting(self):
        for qml in self.files():
            text = qml.read_text()
            for body in self.text_blocks(text):
                if "Dot.labelFont" in body:
                    self.assertIn("font.hintingPreference: Font.PreferFullHinting", body, qml.name)

    def test_square_rectangles_are_not_antialiased(self):
        for name in ("DotIcon.qml", "DotTile.qml"):
            text = (self.ROOT / "desktop/plasma-dot-common" / name).read_text()
            self.assertIn("antialiasing: false", text, name)


class DotIconGlyphs(unittest.TestCase):
    COMMON = pathlib.Path(ROOT) / "desktop/plasma-dot-common"

    @classmethod
    def generator(cls):
        import importlib.util
        sys.dont_write_bytecode = True
        spec = importlib.util.spec_from_file_location("make_glyphs", cls.COMMON / "make-glyphs.py")
        mod = importlib.util.module_from_spec(spec)
        spec.loader.exec_module(mod)
        return mod

    def test_committed_glyphs_equal_a_fresh_run_of_the_generator(self):
        fresh = self.generator().build(self.COMMON / "icons")
        self.assertEqual((self.COMMON / "DotGlyphs.js").read_text(), fresh)
        self.assertTrue(fresh.startswith(".pragma library"))
        self.assertRegex((self.COMMON / "qmldir").read_text(), r"(?m)^DotGlyphs 1\.0 DotGlyphs\.js$")

    def test_generator_refuses_what_it_does_not_understand(self):
        mod = self.generator()
        for bad in ('<svg viewBox="0 0 24 24"><path d="M0 0C1 1 2 2 3 3z"/></svg>',
                    '<svg viewBox="0 0 24 24"><circle cx="1" cy="1" r="1"/></svg>',
                    '<svg viewBox="0 0 16 16"><path d="M0 0h1v1z"/></svg>'):
            with self.assertRaises(SystemExit):
                mod.glyph("bad", bad)

    def test_every_glyph_matches_an_rsvg_render_at_half_alpha(self):
        import shutil
        if shutil.which("rsvg-convert") is None:
            self.skipTest("rsvg-convert is not installed")
        try:
            from PIL import Image
        except ImportError:
            self.skipTest("Pillow is not installed")
        import io
        glyphs = json.loads(re.search(r"var glyphs = (\{.*\})", (self.COMMON / "DotGlyphs.js").read_text(), re.S).group(1))
        svgs = sorted((self.COMMON / "icons").glob("*.svg"))
        self.assertEqual(sorted(g for g in glyphs), [s.stem for s in svgs])
        for svg in svgs:
            png = subprocess.run(["rsvg-convert", "-w", "24", "-h", "24", "-f", "png", "--stylesheet=/dev/null", str(svg)],
                                 check=True, capture_output=True).stdout
            im = Image.open(io.BytesIO(png)).convert("RGBA")
            want = {(x, y) for y in range(24) for x in range(24) if im.getpixel((x, y))[3] >= 128}
            got = {(x + i, y) for x, y, w in glyphs[svg.stem] for i in range(w)}
            self.assertEqual(got, want, svg.name)
            self.assertTrue(got, svg.name)


class DotFontCells(unittest.TestCase):
    COMMON = pathlib.Path(ROOT) / "desktop/plasma-dot-common"
    EXPECTED_P = [[1, 3, 4], [1, 4, 1], [5, 4, 1], [1, 5, 1], [5, 5, 1], [1, 6, 1], [5, 6, 1], [1, 7, 4],
                  [1, 8, 1], [1, 9, 1], [1, 10, 1]]

    def glyphs(self):
        text = (self.COMMON / "DotFont.js").read_text()
        return json.loads(re.search(r"var glyphs = (\{.*\})", text, re.S).group(1))

    def test_committed_cells_for_P_and_the_licence_header(self):
        self.assertEqual(self.glyphs()["P"], self.EXPECTED_P)
        head = (self.COMMON / "DotFont.js").read_text().split("var cols")[0]
        self.assertIn("Copyright 2022-2024 Helena Zhang", head)
        self.assertIn("SIL Open Font License 1.1, see desktop/fonts/departure-mono/OFL.txt", head)
        ofl = (ROOT_PATH / "desktop/fonts/departure-mono/OFL.txt").read_text()
        self.assertNotRegex(ofl, r"(?i)with Reserved Font Name")

    def test_charset_and_grid(self):
        g = self.glyphs()
        for cp in list(range(0x20, 0x7F)) + list(range(0xA0, 0x100)) + [0xB7, 0xB0, 0x25, 0x2026]:
            self.assertIn(chr(cp), g, hex(cp))
        for ch, runs in g.items():
            for x, y, w in runs:
                self.assertTrue(0 <= x and x + w <= 7 and 0 <= y < 14, ch)

    def test_glyphs_are_registered_and_installed(self):
        self.assertRegex((self.COMMON / "qmldir").read_text(), r"(?m)^DotFont 1\.0 DotFont\.js$")
        self.assertIn("desktop/plasma-dot-common/DotFont.js ", (ROOT_PATH / "Containerfile").read_text())
        self.assertIn("DotFont.js", (ROOT_PATH / "NOTICE.md").read_text())

    def test_a_fresh_run_of_the_generator_equals_the_committed_file(self):
        try:
            import fontTools  # noqa: F401
        except ImportError:
            self.skipTest("fontTools is not installed")
        sys.dont_write_bytecode = True
        import importlib.util
        spec = importlib.util.spec_from_file_location("make_glyphs", self.COMMON / "make-glyphs.py")
        mod = importlib.util.module_from_spec(spec)
        spec.loader.exec_module(mod)
        fresh = mod.build_font(ROOT_PATH / "desktop/fonts/departure-mono/DepartureMono-Regular.otf")
        self.assertEqual((self.COMMON / "DotFont.js").read_text(), fresh)


class DotMatrixGlyphs(unittest.TestCase):
    """The glyph table in DotNumber.qml equals the approved wall's (make3.py) for digits and the colon."""
    def test_glyph_rows_equal_the_wall_source(self):
        src = pathlib.Path("/home/Ram/arkaos/design-sources/dot-theme/pixel-v3/make3.py")
        if not src.exists():
            self.skipTest("the wall's make3.py is not on this machine")
        wall = dict(re.findall(r"'(.)':\"([01 ]+)\"", src.read_text()))
        qml = (pathlib.Path(ROOT) / "desktop/plasma-dot-common/DotNumber.qml").read_text()
        mine = dict(re.findall(r'"(.)": "([01 ]+)"', qml))
        for ch, rows in wall.items():
            self.assertEqual(mine[ch], rows, ch)
        self.assertEqual(set(mine) - set(wall), {"-", " "})
        self.assertEqual(mine["-"].split()[3], "11111")

    def test_bar_is_registered_and_uses_the_wall_geometry(self):
        common = pathlib.Path(ROOT) / "desktop/plasma-dot-common"
        self.assertRegex((common / "qmldir").read_text(), r"(?m)^DotBar 1\.0 DotBar\.qml$")
        qml = (common / "DotBar.qml").read_text()
        self.assertIn("readonly property int pitch: 12", qml)
        self.assertIn("readonly property int dotRadius: 4", qml)
        self.assertIn("Accessible.role: Accessible.ProgressBar", qml)

    def test_every_glyph_has_seven_rows_of_equal_width(self):
        qml = (pathlib.Path(ROOT) / "desktop/plasma-dot-common/DotNumber.qml").read_text()
        for ch, rows in re.findall(r'"(.)": "([01 ]+)"', qml):
            rows = rows.split()
            self.assertEqual(len(rows), 7, ch)
            self.assertEqual(len({len(r) for r in rows}), 1, ch)


class DotClockWidget(unittest.TestCase):
    def test_the_widget_id_matches_where_the_image_installs_it(self):
        root = pathlib.Path(__file__).resolve().parent.parent
        meta = json.loads((root / "desktop/plasma-dotclock/metadata.json").read_text())
        self.assertEqual(meta["KPlugin"]["Id"], "org.nizho.dotclock")
        self.assertIn("COPY desktop/plasma-dotclock /usr/share/plasma/plasmoids/org.nizho.dotclock",
                      (root / "Containerfile").read_text())
        qml = (root / "desktop/plasma-dotclock/contents/ui/main.qml").read_text()
        self.assertIn("fullRepresentation: DotFrame {", qml)
        self.assertRegex(qml, r"cols: 2\s+rows: 1")
        self.assertNotRegex(qml, r"\bText\s*\{")
        for needle in ("DotNumber {", "maxWidth: parent.width - Dot.padding * 2", "Dot.snap(Dot.capY,",
                       "Dot.snap(Dot.numY,", "Dot.snap(Dot.footY,", "ClockText.city(clock.timeZone)",
                       "Clock { id: clock; trackSeconds: false }"):
            self.assertIn(needle, qml)
        for gone in ("Dot.mark(", "numberFont", "Dot.dotMid", "Dot.dotBig", "new Date()", "Timer {"):
            self.assertNotIn(gone, qml)
        js = (root / "desktop/plasma-dot-common/Dot.js").read_text()
        for name, v in (("capY", 20), ("numY", 58), ("footY", 158)):
            self.assertRegex(js, r"var %s = %d\b" % (name, v))
        for gone in ("dotMid", "dotBig"):
            self.assertNotIn(gone, js)


class DotTimeWidgets(unittest.TestCase):
    """The Dot clock and date widgets: package ids, install lines, the Clock members they use, config and
    accessibility."""
    ROOT = pathlib.Path(ROOT)
    COMMON = ROOT / "desktop/plasma-dot-common"
    WIDGETS = {
        "plasma-dot-analogclock": ("org.nizho.dot.analogclock", "Dot analog clock"),
        "plasma-dot-date": ("org.nizho.dot.date", "Dot date"),
        "plasma-dot-worldclock": ("org.nizho.dot.worldclock", "Dot world clock"),
    }

    def clock_members(self):
        for line in (self.COMMON / "QMLTYPES").read_text().splitlines():
            if line.startswith("org/kde/plasma/clock Clock "):
                return set(line.split()[2:])
        self.fail("QMLTYPES has no Clock line")

    def test_metadata_and_containerfile_copy(self):
        text = (self.ROOT / "Containerfile").read_text()
        for folder, (wid, name) in self.WIDGETS.items():
            meta = json.loads((self.ROOT / "desktop" / folder / "metadata.json").read_text())
            k = meta["KPlugin"]
            self.assertEqual((k["Id"], k["Name"], k["License"]), (wid, name, "GPL-3.0-or-later"))
            self.assertEqual(k["Category"], "Date and Time")
            self.assertTrue(k["Icon"])
            self.assertEqual(meta["X-Plasma-API-Minimum-Version"], "6.0")
            self.assertIn("COPY desktop/%s /usr/share/plasma/plasmoids/%s\n" % (folder, wid), text)

    def test_icon_is_the_clock_icon_for_the_analog_clock(self):
        meta = json.loads((self.ROOT / "desktop/plasma-dot-analogclock/metadata.json").read_text())
        self.assertEqual(meta["KPlugin"]["Icon"], "preferences-system-time")

    def test_every_clock_member_a_widget_sets_or_reads_is_checked(self):
        allowed = self.clock_members()
        for folder in self.WIDGETS:
            qml = (self.ROOT / "desktop" / folder / "contents/ui/main.qml").read_text()
            self.assertRegex(qml, r"(?m)^import org\.kde\.plasma\.clock$")
            blocks = re.findall(r"Clock \{([^}]*)\}", qml)
            self.assertTrue(blocks, folder)
            used = set()
            for b in blocks:
                used.update(re.findall(r"(\w+):", b.replace("id:", "")))
            used.update(re.findall(r"\b(?:clock|zoneClock|localClock)\.(\w+)", qml))
            self.assertLessEqual(used, allowed, (folder, used - allowed))

    def test_widgets_are_labelled_text_and_not_tab_stops(self):
        for folder in self.WIDGETS:
            qml = (self.ROOT / "desktop" / folder / "contents/ui/main.qml").read_text()
            self.assertRegex(qml, r"Accessible\.role: .*Accessible\.StaticText", folder)
            self.assertIn("Accessible.name:", qml, folder)
            self.assertNotIn("interactive: true", qml, folder)

    def test_analog_clock_seconds_setting(self):
        base = self.ROOT / "desktop/plasma-dot-analogclock/contents"
        root = ET.parse(base / "config/main.xml").getroot()
        ns = {"k": "http://www.kde.org/standards/kcfg/1.0"}
        entry = root.find(".//k:entry[@name='showSeconds']", ns)
        self.assertEqual(entry.get("type"), "Bool")
        self.assertEqual(entry.find("k:default", ns).text, "true")
        self.assertIn("configGeneral.qml", (base / "config/config.qml").read_text())
        cfg = (base / "ui/configGeneral.qml").read_text()
        self.assertIn("cfg_showSeconds", cfg)
        self.assertIn('i18n("Show the seconds hand")', cfg)
        qml = (base / "ui/main.qml").read_text()
        self.assertIn("trackSeconds: root.showSeconds", qml)
        self.assertIn("visible: root.showSeconds", qml)
        self.assertIn("Plasmoid.configuration.showSeconds", qml)

    def test_analog_clock_hands_use_the_wall_sizes_and_the_mark(self):
        qml = (self.ROOT / "desktop/plasma-dot-analogclock/contents/ui/main.qml").read_text()
        for size in ("width: 4; height: 28; radius: 2", "width: 3; height: 40", "width: 1.5; height: 44",
                     "width: 8; height: 8; radius: 4"):
            self.assertIn(size, qml)
        self.assertIn("Dot.mark(tile.kind, tile.dark)", qml)
        self.assertIn('shape: "circle"', qml)
        self.assertEqual(qml.count("transformOrigin: Item.Bottom"), 3)

    def test_world_clock_settings_and_empty_state(self):
        base = self.ROOT / "desktop/plasma-dot-worldclock/contents"
        root = ET.parse(base / "config/main.xml").getroot()
        ns = {"k": "http://www.kde.org/standards/kcfg/1.0"}
        for name in ("timeZone", "label"):
            entry = root.find(".//k:entry[@name='%s']" % name, ns)
            self.assertEqual(entry.get("type"), "String", name)
            self.assertEqual(entry.find("k:default", ns).text or "", "", name)
        self.assertIn("configGeneral.qml", (base / "config/config.qml").read_text())
        cfg = (base / "ui/configGeneral.qml").read_text()
        for needle in ("import org.kde.plasma.workspace.timezoneselector", "TimeZoneUtils.availableTimeZoneIds()",
                       "Zones.filter(allIds, search.text)", "Kirigami.SearchField", "cfg_timeZone", "cfg_label",
                       'i18n("Name to show:")'):
            self.assertIn(needle, cfg)
        qml = (base / "ui/main.qml").read_text()
        self.assertIn('Plasmoid.internalAction("configure")', qml)
        self.assertIn("Accessible.role: root.configured ? Accessible.StaticText : Accessible.Button", qml)
        self.assertIn("interactive: !root.configured", qml)
        self.assertIn('i18n("Pick a city")', qml)
        self.assertIn('i18n("Click to choose")', qml)
        self.assertIn("Clock { id: zoneClock; timeZone:", qml)
        self.assertIn("Clock { id: localClock }", qml)
        self.assertIn("maxWidth: parent.width - Dot.padding * 2", qml)
        matrix = (self.COMMON / "DotNumber.qml").read_text()
        self.assertIn("5x7 dot matrix", matrix)
        self.assertNotIn("Dot.numberFont", matrix)

    def test_date_tile_uses_a_serif_day_number_and_the_long_weekday(self):
        qml = (self.ROOT / "desktop/plasma-dot-date/contents/ui/main.qml").read_text()
        self.assertIn('font.family: "Noto Serif"', qml)
        self.assertIn("font.pixelSize: 54", qml)
        self.assertIn("Qt.locale().dayName(root.now.getDay(), Locale.LongFormat).toUpperCase()", qml)
        self.assertIn("Qt.formatDate(root.now, Locale.LongFormat)", qml)
        self.assertIn("trackSeconds: false", qml)


class GeistFonts(unittest.TestCase):
    def test_containerfile_installs_geist_and_removes_its_preferred_font_confs_in_the_same_run(self):
        root = pathlib.Path(__file__).resolve().parent.parent
        text = (root / "Containerfile").read_text()
        runs = [r for r in re.split(r"\n(?=[A-Z]+ )", text) if "vercel-geist-fonts" in r and r.startswith("RUN")]
        self.assertEqual(len(runs), 1)
        run = runs[0]
        self.assertIn("vercel-geist-mono-fonts", run)
        self.assertIn("rm -f /etc/fonts/conf.d/63-vercel-geist.conf /etc/fonts/conf.d/63-vercel-geist-mono.conf", run)
        self.assertLess(run.index("dnf install"), run.index("rm -f"))
        self.assertIn("fc-list : family | grep -qx 'Geist Mono'", run)
        self.assertIn("fc-list : family | grep -qx 'Geist' &&", run)
        self.assertIn("! fc-match -f '%{family}' sans-serif", run)
        self.assertIn("! fc-match -f '%{family}' monospace", run)


class DepartureMonoFont(unittest.TestCase):
    ROOT = pathlib.Path(__file__).resolve().parent.parent
    DIR = ROOT / "desktop/fonts/departure-mono"

    def test_font_licence_and_source_are_vendored(self):
        otf = self.DIR / "DepartureMono-Regular.otf"
        self.assertGreater(otf.stat().st_size, 10000)
        self.assertEqual(otf.read_bytes()[:4], b"OTTO")
        self.assertIn("SIL OPEN FONT LICENSE Version 1.1", (self.DIR / "OFL.txt").read_text())
        src = (self.DIR / "SOURCE").read_text()
        self.assertIn("rektdeckard/departure-mono", src)
        self.assertRegex(src, r"sha256: [0-9a-f]{64}")

    def test_notice_row_exists(self):
        notice = (self.ROOT / "NOTICE.md").read_text()
        self.assertRegex(notice, r"\| Departure Mono \| `desktop/fonts/departure-mono/`.*SIL Open Font License 1\.1")

    def test_containerfile_copies_font_and_licence_and_refreshes_the_cache(self):
        text = (self.ROOT / "Containerfile").read_text()
        self.assertIn("COPY desktop/fonts/departure-mono/DepartureMono-Regular.otf /usr/share/fonts/nizho-departure-mono/", text)
        self.assertIn("COPY desktop/fonts/departure-mono/OFL.txt /usr/share/licenses/nizho-departure-mono/OFL.txt", text)
        self.assertIn("fc-cache -s /usr/share/fonts/nizho-doto /usr/share/fonts/nizho-departure-mono && fc-list : family | grep -qx 'Departure Mono'", text)


class DotIcons(unittest.TestCase):
    LOOKS = {"Nizho-Dot": ("#F4F4F2", "#000", "#141414", "Nizho-Light"),
             "Nizho-Dot-Dark": ("#1B1B1B", "#fff", "#EDEDEB", "Nizho")}

    @classmethod
    def setUpClass(cls):
        cls.dir = tempfile.TemporaryDirectory()
        cls.src = pathlib.Path(ROOT) / "desktop/nizho-icons-dot"
        subprocess.run([sys.executable, "-I", str(cls.src / "make-dot-icons.py"), str(cls.src / "glyphs"),
                        str(cls.src / "icons.tsv"), cls.dir.name], check=True)
        cls.out = pathlib.Path(cls.dir.name)
        cls.rows = [l.split("\t") for l in (cls.src / "icons.tsv").read_text().splitlines() if l.strip()]

    @classmethod
    def tearDownClass(cls):
        cls.dir.cleanup()

    def test_index_theme(self):
        for theme, (_, _, _, inherits) in self.LOOKS.items():
            cp = configparser.ConfigParser(interpolation=None)
            cp.read(self.out / theme / "index.theme")
            self.assertEqual(cp["Icon Theme"]["Inherits"], inherits)
            self.assertEqual(cp["Icon Theme"]["Directories"], "scalable/apps,scalable/places")

    def test_every_name_exists_in_both_themes_and_parses(self):
        for theme, (tile, stroke, glyph, _) in self.LOOKS.items():
            for _, names in self.rows:
                for name in names.split():
                    sub = "places" if name.startswith("user-trash") else "apps"
                    f = self.out / theme / "scalable" / sub / (name + ".svg")
                    self.assertTrue(f.is_file() and not f.is_symlink(), f)
                    root = ET.parse(f).getroot()
                    self.assertEqual(root.get("viewBox"), "0 0 64 64")
                    text = f.read_text()
                    self.assertIn('rx="15"', text)
                    self.assertIn(f'fill="{tile}"', text)
                    self.assertIn(f'stroke="{stroke}"', text)
                    self.assertIn(f'fill="{glyph}"', text)
                    self.assertNotIn("currentColor", text)

    def test_glyphs_vendored_with_licence_and_source(self):
        for glyph, _ in self.rows:
            self.assertTrue((self.src / "glyphs" / (glyph + ".svg")).is_file(), glyph)
        self.assertIn("MIT", (self.src / "glyphs/LICENSE").read_text())
        source = (self.src / "glyphs/SOURCE").read_text()
        self.assertIn("pixelarticons 2.4.2", source)
        self.assertIn("Integrity: sha512-BZKSU5ckLuioZCzES4fEmdQfnI8XEiQlHljdIVk+N6+KH7vTBQJNtMs+V0LQF7nC7cZbKT0qBXFOsT35sl8uhg==", source)
        self.assertIn("Gerrit Halfmann", (self.src / "glyphs/LICENSE").read_text())
        self.assertEqual(len(list((self.src / "glyphs").glob("*.svg"))), len({g for g, _ in self.rows}))
        self.assertEqual(len(self.rows), 23)

    def test_logo_icons_are_never_overridden(self):
        names = {n for _, names in self.rows for n in names.split()}
        for logo in ("nizho-dashboard", "start-here", "nizho", "nizho-mark"):
            self.assertNotIn(logo, names)
        self.assertFalse([n for n in names if n.startswith(("distributor-logo", "start-here"))])
        self.assertNotIn("nizho-bluetooth", names)  # pixelarticons has no Bluetooth glyph

    def test_glyphs_are_drawn_crisp_at_whole_scale(self):
        for theme in self.LOOKS:
            text = (self.out / theme / "scalable/apps/nizho-settings.svg").read_text()
            self.assertIn('transform="translate(8 8) scale(2)"', text)
            self.assertIn('shape-rendering="crispEdges"', text)

    def test_no_third_party_brand_names(self):
        for f in self.out.rglob("*"):
            self.assertNotRegex(f.name.lower(), r"firefox|mozilla")
        self.assertFalse([f for f in self.out.rglob("*") if f.is_symlink()])

    def test_containerfile(self):
        text = (pathlib.Path(ROOT) / "Containerfile").read_text()
        self.assertIn("AS dot-icons-builder", text)
        self.assertIn("python3 -I /src/make-dot-icons.py", text)
        self.assertIn("COPY --from=dot-icons-builder /out/ /usr/share/icons/", text)
        self.assertIn("COPY desktop/nizho-icons-dot/glyphs/LICENSE /usr/share/licenses/nizho-icons-dot/PIXELARTICONS-LICENSE.txt", text)
        self.assertIn("gtk-update-icon-cache -q -f /usr/share/icons/Nizho-Dot &&", text)
        self.assertIn("gtk-update-icon-cache -q -f /usr/share/icons/Nizho-Dot-Dark", text)


def luminance(hex_colour):
    c = [int(hex_colour[i:i + 2], 16) / 255 for i in (1, 3, 5)]
    c = [v / 12.92 if v <= 0.03928 else ((v + 0.055) / 1.055) ** 2.4 for v in c]
    return 0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2]


def contrast(a, b):
    hi, lo = sorted((luminance(a), luminance(b)), reverse=True)
    return (hi + 0.05) / (lo + 0.05)


class DotWidgetCommon(unittest.TestCase):
    """The shared Dot components (org.nizho.dot) and the Plasma modules the Dot widgets import."""
    ROOT = pathlib.Path(ROOT)
    COMMON = ROOT / "desktop/plasma-dot-common"
    TABLE = {("w", False): ("#FFFFFF", "#0A0A0A"), ("w", True): ("#161616", "#F2F2F0"),
             ("inv", False): ("#0A0A0A", "#F2F2F0"), ("inv", True): ("#F2F2F0", "#0A0A0A"),
             ("acc", False): ("#F05A24", "#0A0A0A"), ("acc", True): ("#F05A24", "#0A0A0A")}
    SUB = {("w", False): "#5C5C5C", ("w", True): "#9C9C9C", ("inv", False): "#A8A8A8", ("inv", True): "#555555"}

    @classmethod
    def folders(cls):
        return [p for p in sorted((cls.ROOT / "desktop").glob("plasma-dot*")) if p.is_dir()]

    @classmethod
    def objects_from_source(cls):
        js = (cls.COMMON / "Dot.js").read_text()
        found = re.findall(r'\{ bg: "(#\w+)", fg: "(#\w+)", sub: "([^"]+)", dim: "([^"]+)" \}', js)
        assert len(found) == 5, found
        keys = [("inv", True), ("inv", False), ("acc", False), ("w", True), ("w", False)]
        return dict(zip(keys, found))

    @classmethod
    def colours_from_source(cls):
        out = {k: v[:2] for k, v in cls.objects_from_source().items()}
        out[("acc", True)] = out[("acc", False)]
        return out

    def test_every_org_kde_import_is_in_imports(self):
        listed = set((self.COMMON / "IMPORTS").read_text().split())
        self.assertTrue(listed)
        seen = set()
        for folder in self.folders():
            for qml in folder.rglob("*.qml"):
                for mod in re.findall(r"^\s*import\s+(org\.kde\.[\w.]+)", qml.read_text(), re.M):
                    seen.add(mod.replace(".", "/"))
                    self.assertIn(mod.replace(".", "/"), listed, f"{qml.name} imports {mod}")
        self.assertIn("org/kde/kirigami", seen)

    def test_imports_file_has_plain_module_paths_only(self):
        for line in (self.COMMON / "IMPORTS").read_text().splitlines():
            self.assertRegex(line, r"^org/kde/[A-Za-z0-9_/]+$")

    def test_qmldir_lists_every_qml_file_and_the_js_library(self):
        qmldir = (self.COMMON / "qmldir").read_text()
        self.assertTrue(qmldir.startswith("module org.nizho.dot\n"))
        for qml in self.COMMON.glob("*.qml"):
            self.assertRegex(qmldir, r"(?m)^%s \d+\.\d+ %s$" % (qml.stem, re.escape(qml.name)), qml.name)
        self.assertRegex(qmldir, r"(?m)^Dot \d+\.\d+ Dot\.js$")
        self.assertTrue((self.COMMON / "Dot.js").read_text().startswith(".pragma library"))

    def test_colours_equal_the_approved_table(self):
        got = self.colours_from_source()
        for key, want in self.TABLE.items():
            self.assertEqual(tuple(c.lower() for c in got[key]), tuple(c.lower() for c in want), key)

    def test_sub_and_dim_equal_the_wall(self):
        got = self.objects_from_source()
        for key, sub in self.SUB.items():
            self.assertEqual(got[key][2].lower(), sub.lower(), key)
        # Solid colours measured from the still (wall3-orange.png, light wall on top, dark wall below).
        self.assertEqual(got[("acc", False)][2:], ("#612813", "#C24A1F"))
        self.assertEqual(got[("w", False)][3], "#DFDFDF")
        self.assertEqual(got[("w", True)][3], "#363636")
        self.assertEqual(got[("inv", False)][3], "#383838")
        self.assertEqual(got[("inv", True)][3], "#CFCFCD")

    def test_no_colour_token_has_alpha(self):
        for key, vals in self.objects_from_source().items():
            for v in vals:
                self.assertRegex(v, r"^#[0-9A-Fa-f]{6}$", f"{key}: {v} is not a solid #RRGGBB")

    def test_no_rgba_strings_in_dot_js(self):
        self.assertNotIn("rgba(", (self.COMMON / "Dot.js").read_text())

    def test_page_colours(self):
        js = (self.COMMON / "Dot.js").read_text()
        self.assertIn('function page(dark) { return dark ? "#000000" : "#D6D6D0" }', js)

    def test_mark_is_the_plain_text_colour_of_the_tile(self):
        js = (self.COMMON / "Dot.js").read_text()
        self.assertRegex(js, r"function mark\(kind, dark\)\s*\{\s*return colours\(kind, dark\)\.fg\s*\}")

    def test_no_tile_kind_uses_the_old_names(self):
        for folder in self.folders():
            for qml in folder.rglob("*.qml"):
                self.assertNotRegex(qml.read_text(), r'kind: "[kc]"|checkedKind: "[kc]"|Kind\(\s*"[kc]"', qml.name)

    def test_label_is_one_shared_component_of_whole_pixel_cells(self):
        js = (self.COMMON / "Dot.js").read_text()
        self.assertIn('var labelFont = "Departure Mono"', js)
        self.assertNotIn("labelPx", js)
        label = (self.COMMON / "DotLabel.qml").read_text()
        for needle in ("DotFont.glyphs", "Math.round(2 * Screen.devicePixelRatio)", "antialiasing: false",
                       "text.toUpperCase()", "Accessible.name: text", "renderType: Text.NativeRendering"):
            self.assertIn(needle, label)
        self.assertNotIn("CurveRendering", label)
        for qml in self.COMMON.parent.glob("plasma-dot*/**/*.qml"):
            if qml.name != "DotLabel.qml":
                self.assertNotIn("Dot.labelFont", qml.read_text(), qml.name)

    def test_the_old_cobalt_is_gone_from_the_dot_files(self):
        old = re.compile(r"3D5AFE|1F3FD1|5B7CFF|91,\s*124,\s*255|31,\s*63,\s*209|61,\s*90,\s*254", re.I)
        files = [self.ROOT / "desktop/NizhoDot.colors", self.ROOT / "desktop/NizhoDotLight.colors",
                 self.ROOT / "scripts/qml-tests"]
        files += [self.ROOT / "nizho-shell/nizho-shell-common/src/theme.rs",
                  self.ROOT / "nizho-shell/nizho-settings/src/main.rs",
                  self.ROOT / "system/nizho-apply-look", self.ROOT / "scripts/test-oobe-apply.py"]
        for folder in self.folders():
            files.append(folder)
        for f in files:
            for p in ([f] if f.is_file() else [x for x in f.rglob("*") if x.is_file()]):
                if p.suffix in (".qml", ".js", ".colors", ".json", ".xml", ".svg", ".tsv", ".rs", ".py") or p.name == "nizho-apply-look":
                    self.assertIsNone(old.search(p.read_text()), str(p))

    def test_sizes(self):
        js = (self.COMMON / "Dot.js").read_text()
        for name, value in (("tile", 192), ("radius", 26), ("pillHeight", 52), ("circleButton", 52),
                            ("padding", 20), ("gap", 16), ("captionSize", "22")):
            self.assertRegex(js, r"var %s = %s\b" % (name, value))

    def test_frame_sizes_come_from_tile_and_gap(self):
        js = (self.COMMON / "Dot.js").read_text()
        self.assertIn("function frameSize(cols, rows)", js)
        self.assertIn("{ w: cols * tile + (cols - 1) * gap, h: rows * tile + (rows - 1) * gap }", js)
        frame = (self.COMMON / "DotFrame.qml").read_text()
        self.assertIn("Layout.minimumWidth: baseW\n", frame)
        self.assertIn("Layout.minimumHeight: baseH\n", frame)
        self.assertIn("readonly property int s: Math.max(1, Math.floor(Math.min(width / baseW, height / baseH)))", frame)
        self.assertIn("transformOrigin: Item.TopLeft", frame)
        self.assertIn("x: Dot.snap((frame.width - frame.baseW * frame.s) / 2, Screen.devicePixelRatio)", frame)
        self.assertNotIn("anchors.centerIn", frame)

    def test_every_dot_widget_draws_on_a_dot_frame(self):
        mains = sorted(self.ROOT.glob("desktop/plasma-dot-*/contents/ui/main.qml"))
        self.assertTrue(mains)
        for qml in mains:
            self.assertRegex(qml.read_text(), r"fullRepresentation: DotFrame \{", str(qml))

    def test_text_contrast_is_at_least_4_5(self):
        for key, (bg, fg) in self.TABLE.items():
            self.assertGreaterEqual(contrast(bg, fg), 4.5, key)

    def test_secondary_text_contrast_is_at_least_4_5_on_plain_tiles(self):
        for key, sub in self.SUB.items():
            self.assertGreaterEqual(contrast(self.TABLE[key][0], sub), 4.5, key)

    def test_toggles_are_black_when_on_and_icons_use_file_urls(self):
        for name in ("DotCircle.qml", "DotPill.qml"):
            text = (self.COMMON / name).read_text()
            self.assertIn('property string checkedKind: "inv"', text, name)
            self.assertIn("Dot.colours(checked ? checkedKind : kind, dark)", text, name)
            self.assertNotIn('checked ? "c"', text, name)
        icon = (self.COMMON / "DotIcon.qml").read_text()
        self.assertIn("DotGlyphs.glyphs[name]", icon)
        for banned in ("Image {", "MultiEffect", "renderScale", "dot-glyphs"):
            self.assertNotIn(banned, icon)

    def test_only_interactive_tiles_take_focus(self):
        text = (self.COMMON / "DotTile.qml").read_text()
        self.assertIn("property bool interactive: false", text)
        self.assertIn("activeFocusOnTab: interactive", text)

    def test_square_tile_is_two_crossing_rectangles_with_a_4px_step(self):
        text = (self.COMMON / "DotTile.qml").read_text()
        self.assertIn("readonly property real step: Dot.snap(4, Screen.devicePixelRatio)", text)
        self.assertIn("y: tile.step; height: tile.height - tile.step * 2", text)
        self.assertIn("x: tile.step; width: tile.width - tile.step * 2", text)
        self.assertNotIn("Shape", text)
        self.assertNotIn("radius: Dot.radius", text)

    def test_every_icon_a_qml_file_names_exists(self):
        icons = self.COMMON / "icons"
        used = set()
        for folder in self.folders():
            for qml in folder.rglob("*.qml"):
                text = qml.read_text()
                used.update(re.findall(r"DotIcon\s*\{[^}]*?\bname:\s*\"([\w-]+)\"", text))
                used.update(re.findall(r"dot-glyphs/([\w-]+)\.svg", text))
        for name in used:
            self.assertTrue((icons / (name + ".svg")).is_file(), name)
        for svg in icons.glob("*.svg"):
            self.assertIn("<svg", svg.read_text(), svg.name)

    def test_icons_have_licence_and_source(self):
        self.assertIn("MIT", (self.COMMON / "icons/LICENSE").read_text())
        source = (self.COMMON / "icons/SOURCE").read_text()
        want = re.search(r"Integrity: (\S+)", (self.ROOT / "desktop/nizho-icons-dot/glyphs/SOURCE").read_text()).group(1)
        self.assertIn("Integrity: " + want, source)

    def test_no_nothing_or_glyph_wording(self):
        for folder in self.folders():
            for f in folder.rglob("*"):
                if f.is_file() and f.suffix != ".svg" and f.name != "LICENSE":
                    text = f.read_text()
                    self.assertNotRegex(text, r"\bNothing\b", f.name)
                    self.assertNotRegex(text, r"\bGlyph\b", f.name)

    def test_containerfile_installs_the_module_icons_licence_and_checks_imports(self):
        text = (self.ROOT / "Containerfile").read_text()
        dest = "/usr/lib64/qt6/qml/org/nizho/dot/"
        copy = [l for l in text.splitlines() if l.startswith("COPY desktop/plasma-dot-common/qmldir")]
        self.assertEqual(len(copy), 1)
        self.assertTrue(copy[0].endswith(" " + dest))
        for f in ["qmldir", "Dot.js", "DotGlyphs.js"] + [p.name for p in self.COMMON.glob("*.qml")]:
            self.assertIn("desktop/plasma-dot-common/" + f + " ", copy[0])
        self.assertNotIn("icons", copy[0])
        self.assertNotIn("/usr/share/nizho/dot-glyphs", text)
        self.assertIn("COPY desktop/plasma-dot-common/icons/LICENSE /usr/share/licenses/nizho-dot-widgets/PIXELARTICONS-LICENSE.txt\n", text)
        self.assertIn("RUN --mount=type=bind,source=desktop/plasma-dot-common/IMPORTS,target=/tmp/dot-imports", text)
        run = text[text.index("RUN --mount=type=bind,source=desktop/plasma-dot-common/IMPORTS"):]
        run = run[:run.index("\n# ")] if "\n# " in run else run
        self.assertIn("/usr/lib64/qt6/qml/$m/qmldir", run)
        self.assertIn("exit 1", run)
        self.assertIn("/usr/share/dbus-1/services/org.kde.kscreen.osdService.service", run)


class DotDataWidgets(unittest.TestCase):
    """The Dot widgets that read Plasma's private models: package id, install line, and that every model
    member they use is one the image build checks for."""
    ROOT = pathlib.Path(ROOT)
    COMMON = ROOT / "desktop/plasma-dot-common"
    WIDGETS = {
        "plasma-dot-battery": dict(id="org.nizho.dot.battery", name="Dot battery", var="bat",
                                   module="org/kde/plasma/private/battery", type="BatteryControlModel"),
        "plasma-dot-powermode": dict(id="org.nizho.dot.powermode", name="Dot power mode", var="ppc",
                                     module="org/kde/plasma/private/batterymonitor", type="PowerProfilesControl"),
    }

    def qmltypes(self):
        out = {}
        for line in (self.COMMON / "QMLTYPES").read_text().splitlines():
            if line.strip():
                path, typ, *members = line.split()
                out[(path, typ)] = set(members)
        return out

    def test_metadata_id_and_containerfile_copy(self):
        text = (self.ROOT / "Containerfile").read_text()
        for folder, w in self.WIDGETS.items():
            meta = json.loads((self.ROOT / "desktop" / folder / "metadata.json").read_text())
            self.assertEqual(meta["KPlugin"]["Id"], w["id"])
            self.assertEqual(meta["KPlugin"]["Name"], w["name"])
            self.assertEqual(meta["KPlugin"]["License"], "GPL-3.0-or-later")
            self.assertIn("COPY desktop/%s /usr/share/plasma/plasmoids/%s\n" % (folder, w["id"]), text)
            self.assertTrue((self.ROOT / "desktop" / folder / "contents/ui/main.qml").is_file())

    def test_the_build_checks_every_qmltypes_line(self):
        text = (self.ROOT / "Containerfile").read_text()
        self.assertIn("--mount=type=bind,source=desktop/plasma-dot-common/QMLTYPES,target=/tmp/dot-qmltypes", text)
        run = text[text.index("target=/tmp/dot-qmltypes"):]
        run = run[:run.index("\n# ")]
        self.assertIn("done < /tmp/dot-qmltypes", run)
        self.assertIn("/usr/lib64/qt6/qml/$path/*.qmltypes", run)
        self.assertIn('name: \\"$type\\"', run)
        self.assertIn('name: \\"$member\\"', run)
        self.assertIn("exit 1", run)
        listed = set((self.COMMON / "IMPORTS").read_text().split())
        for (path, typ), members in self.qmltypes().items():
            self.assertIn(path, listed)
            self.assertTrue(members, (path, typ))
            self.assertRegex(path, r"^org/kde/[A-Za-z0-9_/]+$")

    def test_every_model_member_a_widget_uses_is_checked(self):
        table = self.qmltypes()
        for folder, w in self.WIDGETS.items():
            qml = (self.ROOT / "desktop" / folder / "contents/ui/main.qml").read_text()
            used = set(re.findall(r"\b%s\.(\w+)" % w["var"], qml))
            self.assertTrue(used, folder)
            self.assertLessEqual(used, table[(w["module"], w["type"])], folder)
            self.assertRegex(qml, r"\b[A-Za-z]+\.%s \{ id: %s \}" % (w["type"], w["var"]))

    def test_every_import_is_in_the_imports_file(self):
        listed = set((self.COMMON / "IMPORTS").read_text().split())
        for folder in self.WIDGETS:
            for qml in (self.ROOT / "desktop" / folder).rglob("*.qml"):
                for mod in re.findall(r"^\s*import\s+(org\.kde\.[\w.]+)", qml.read_text(), re.M):
                    self.assertIn(mod.replace(".", "/"), listed, (qml.name, mod))
                self.assertRegex(qml.read_text(), r"(?m)^import org\.nizho\.dot$")

    def test_icons_exist_and_no_banned_words(self):
        for folder in self.WIDGETS:
            for f in (self.ROOT / "desktop" / folder).rglob("*"):
                if f.is_file():
                    text = f.read_text()
                    self.assertNotRegex(text, r"\bNothing\b", f.name)
                    self.assertNotRegex(text, r"\bGlyph\b", f.name)
            qml = "\n".join(p.read_text() for p in (self.ROOT / "desktop" / folder).rglob("*.qml"))
            for name in re.findall(r"DotIcon\s*\{[^}]*?\bname:\s*\"([\w-]+)\"", qml):
                self.assertTrue((self.COMMON / "icons" / (name + ".svg")).is_file(), name)

    def test_power_mode_acts_only_on_reported_state(self):
        qml = (self.ROOT / "desktop/plasma-dot-powermode/contents/ui/main.qml").read_text()
        self.assertIn("ppc.setProfile(upcoming)", qml)
        self.assertIn("interactive: root.usable", qml)
        self.assertIn("kind: \"inv\"", qml)
        self.assertIn("Accessible.role: Accessible.Button", qml)
        self.assertIn("text: ModeText.label(ppc.activeProfile, i18n)", qml)
        self.assertEqual(qml.count("ppc.setProfile("), 1)

    def test_battery_status_words_are_translated_by_the_caller(self):
        js = (self.ROOT / "desktop/plasma-dot-battery/contents/ui/text.js").read_text()
        self.assertTrue(js.startswith(".pragma library"))
        self.assertNotIn("Nothing", js)
        qml = (self.ROOT / "desktop/plasma-dot-battery/contents/ui/main.qml").read_text()
        self.assertIn("i18n", qml)
        self.assertIn('bat.hasInternalBatteries ? String(bat.percent) : "--"', qml)
        self.assertIn("BatteryText.short(", qml)
        self.assertIn("Dot.cardRows(num.implicitHeight", qml)
        self.assertNotIn("DotIcon", qml)
        self.assertNotRegex(qml, r"\bRow\s*\{")
        for gone in ("battery-full", "battery-low", "battery-medium", "zap"):
            self.assertFalse((self.ROOT / f"desktop/plasma-dot-common/icons/{gone}.svg").exists(), gone)
            self.assertNotIn(f'"{gone}"', (self.COMMON / "DotGlyphs.js").read_text(), gone)


if __name__ == "__main__":
    unittest.main()
