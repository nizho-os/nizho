#!/usr/bin/env python3
"""Checks the Dot style colour schemes: same layout as their sources, no green, red only on focus, plain grey."""
import configparser
import os
import re
import unittest

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
PAIRS = {"NizhoDot": "Nizho", "NizhoDotLight": "NizhoLight"}
GREEN, RED = "77,180,145", "215,25,33"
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

    def test_red_only_on_decoration_focus(self):
        for dot in PAIRS:
            cp = load(dot)
            for sec in cp.sections():
                for k, v in cp[sec].items():
                    if v == RED:
                        self.assertEqual(k, "DecorationFocus", (dot, sec, k))

    def test_everything_else_is_grey(self):
        for dot in PAIRS:
            cp = load(dot)
            for sec in cp.sections():
                for k, v in cp[sec].items():
                    if not RGB.match(v) or k in SEMANTIC or v == RED:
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


if __name__ == "__main__":
    unittest.main()
