#!/usr/bin/env python3
"""Checks desktop/wallpapers/make-dot.py: sizes, plain grey, background corner, same bytes twice, light != dark."""
import os
import subprocess
import sys
import tempfile
import unittest

from PIL import Image

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
GEN = os.path.join(ROOT, "desktop", "wallpapers", "make-dot.py")
SIZES = ["320x200", "200x320", "480x270"]
BG = {"light": (0xEE, 0xEE, 0xEC), "dark": (0x0A, 0x0A, 0x0A)}


def make(out, mode):
    subprocess.run([sys.executable, "-I", GEN, out, mode] + SIZES, check=True)


def read(out, size):
    with open(os.path.join(out, size + ".jpg"), "rb") as f:
        return f.read()


class DotWallpaper(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.tmp = tempfile.TemporaryDirectory()
        cls.dirs = {}
        for mode in BG:
            for n in (1, 2):
                d = os.path.join(cls.tmp.name, f"{mode}{n}")
                make(d, mode)
                cls.dirs[(mode, n)] = d

    @classmethod
    def tearDownClass(cls):
        cls.tmp.cleanup()

    def test_sizes(self):
        for mode in BG:
            for s in SIZES:
                im = Image.open(os.path.join(self.dirs[(mode, 1)], s + ".jpg"))
                self.assertEqual("%dx%d" % im.size, s)

    def test_corner_is_background(self):
        for mode, bg in BG.items():
            for s in SIZES:
                im = Image.open(os.path.join(self.dirs[(mode, 1)], s + ".jpg")).convert("RGB")
                w, h = im.size
                for pos in ((w - 1, h - 1), (w - 1, 0)):
                    px = im.getpixel(pos)
                    for a, b in zip(px, bg):
                        self.assertLessEqual(abs(a - b), 2, (mode, s, pos, px))

    def test_grey_only(self):
        for mode in BG:
            for s in SIZES:
                im = Image.open(os.path.join(self.dirs[(mode, 1)], s + ".jpg")).convert("RGB")
                for r, g, b in im.getdata():
                    self.assertLessEqual(abs(r - g), 6)
                    self.assertLessEqual(abs(g - b), 6)

    def test_has_dots(self):
        im = Image.open(os.path.join(self.dirs[("light", 1)], "480x270.jpg")).convert("L")
        self.assertLess(im.getextrema()[0], 120)

    def test_deterministic(self):
        for mode in BG:
            for s in SIZES:
                self.assertEqual(read(self.dirs[(mode, 1)], s), read(self.dirs[(mode, 2)], s))

    def test_light_differs_from_dark(self):
        for s in SIZES:
            self.assertNotEqual(read(self.dirs[("light", 1)], s), read(self.dirs[("dark", 1)], s))


if __name__ == "__main__":
    unittest.main()
