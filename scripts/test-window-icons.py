#!/usr/bin/env python3
"""The buttons of GTK windows (Settings, first apps, App Library) are a line, a square and a cross.

GTK asks the icon theme for them. Breeze, from which ours takes what it has not drawn, has arrows there. This checks
that desktop/nizho-icons draws all four itself, in one colour that GTK can change, on whole pixels at 16 px, and that
both looks and the Dot style get them.
"""
import re
import sys
import unittest
import xml.etree.ElementTree as ET
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
ICONS = ROOT / "desktop/nizho-icons"
NS = "{http://www.w3.org/2000/svg}"


def path(name):
    file = ICONS / "scalable/actions" / (name + "-symbolic.svg")
    assert file.is_file() and not file.is_symlink(), "%s is not drawn: Breeze's arrow would be shown" % name
    svg = ET.parse(file).getroot()
    shapes = [e for e in svg.iter() if e.tag != NS + "svg" and e.tag != NS + "style"]
    assert [e.tag for e in shapes] == [NS + "path"], "one filled path: GTK paints fills, not strokes"
    assert shapes[0].get("fill") == "currentColor" and shapes[0].get("stroke") is None
    return svg.get("viewBox"), shapes[0].get("d")


class WindowIcons(unittest.TestCase):
    def test_whole_pixels(self):
        for name in ("window-minimize", "window-maximize", "window-restore"):
            box, d = path(name)
            self.assertEqual(box, "0 0 16 16", name)
            self.assertEqual(re.findall(r"\d*\.\d+", d), [], name)
            self.assertFalse(re.search(r"[a-zC-GI-LN-UW-Y]", d), "%s has only straight sides and round corners" % name)

    def test_they_are_what_they_mean(self):
        numbers = {n: [int(x) for x in re.findall(r"\d+", path(n)[1])] for n in ("window-minimize",)}
        x1, y1, x2, y2, x3 = numbers["window-minimize"]
        self.assertEqual((x1, x2, x3), (3, 13, 3))
        self.assertEqual(y2 - y1, 1, "a line one pixel high")
        self.assertEqual(path("window-maximize")[1].count("Z"), 2, "a square: outside and inside")
        self.assertEqual(path("window-restore")[1].count("Z"), 3, "a square with the corner of another behind it")
        path("window-close")

    def test_every_look_has_them(self):
        theme = (ICONS / "index.theme").read_text()
        self.assertIn("scalable/actions", re.search(r"^Directories=(.*)$", theme, re.M).group(1).split(","))
        image = (ROOT / "Containerfile").read_text()
        self.assertIn("COPY desktop/nizho-icons/ /usr/share/icons/Nizho/", image)
        self.assertIn("cp -a /usr/share/icons/Nizho /usr/share/icons/Nizho-Light", image)
        self.assertFalse(list((ROOT / "desktop/nizho-icons-light").rglob("window-*")))
        dot = (ROOT / "desktop/nizho-icons-dot/make-dot-icons.py").read_text()
        self.assertEqual(set(re.findall(r'inherits="([^"]+)"', dot)), {"Nizho", "Nizho-Light"})


if __name__ == "__main__":
    sys.exit(unittest.main())
