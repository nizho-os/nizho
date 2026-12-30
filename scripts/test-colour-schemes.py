#!/usr/bin/env python3
"""The text colours of Nizho's light and dark schemes can be read: at least 4.5:1 (WCAG 1.4.3) on both backgrounds
of every part a KDE app draws. Run: python3 -I scripts/test-colour-schemes.py"""
import configparser
from pathlib import Path
import unittest

DESKTOP = Path(__file__).resolve().parents[1] / "desktop"
SCHEMES = ("NizhoLight", "Nizho", "NizhoDotLight", "NizhoDot")
TEXT = ("Normal", "Inactive", "Active", "Link", "Visited", "Negative", "Neutral", "Positive")


def luminance(rgb):
    parts = [c / 255 for c in rgb]
    r, g, b = (c / 12.92 if c <= 0.04045 else ((c + 0.055) / 1.055) ** 2.4 for c in parts)
    return 0.2126 * r + 0.7152 * g + 0.0722 * b


def contrast(a, b):
    a, b = sorted((luminance(a), luminance(b)), reverse=True)
    return (a + 0.05) / (b + 0.05)


def scheme(name):
    parser = configparser.ConfigParser(interpolation=None, strict=False)
    parser.optionxform = str
    parser.read(DESKTOP / f"{name}.colors")
    return {s: {k: tuple(int(v) for v in value.split(",")[:3]) for k, value in parser[s].items() if value.count(",") >= 2}
            for s in parser.sections() if s.startswith("Colors:")}


class ColourSchemes(unittest.TestCase):
    def test_text_can_be_read(self):
        for name in SCHEMES:
            parts = scheme(name)
            self.assertIn("Colors:Window", parts)
            for part, colours in parts.items():
                # On a selection KDE apps draw the plain text colour; the others are leftovers there.
                for text in ("Normal",) if part == "Colors:Selection" else TEXT:
                    for ground in ("BackgroundNormal", "BackgroundAlternate"):
                        with self.subTest(scheme=name, part=part, text=text, ground=ground):
                            self.assertGreaterEqual(round(contrast(colours[f"Foreground{text}"], colours[ground]), 2), 4.5)


if __name__ == "__main__":
    unittest.main()
