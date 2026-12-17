#!/usr/bin/env python3
"""Checks the Dot style: colour schemes (same layout as their sources, no green, red only on focus, plain
grey), the Nizho Dot font, and the desktop clock widget's wiring."""
import configparser
import json
import os
import pathlib
import re
import unittest

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
PAIRS = {"NizhoDot": "Nizho", "NizhoDotLight": "NizhoLight"}
GREEN, RED = "77,180,145", "215,25,33"
MARK = {"NizhoDot": "91,124,255", "NizhoDotLight": "31,63,209"}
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



class DotClockWidget(unittest.TestCase):
    def test_the_widget_id_matches_where_the_image_installs_it(self):
        root = pathlib.Path(__file__).resolve().parent.parent
        meta = json.loads((root / "desktop/plasma-dotclock/metadata.json").read_text())
        self.assertEqual(meta["KPlugin"]["Id"], "org.nizho.dotclock")
        self.assertIn("COPY desktop/plasma-dotclock /usr/share/plasma/plasmoids/org.nizho.dotclock",
                      (root / "Containerfile").read_text())
        qml = (root / "desktop/plasma-dotclock/contents/ui/main.qml").read_text()
        self.assertIn('font.family: "Nizho Dot"', qml)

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


if __name__ == "__main__":
    unittest.main()
