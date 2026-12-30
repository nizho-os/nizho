#!/usr/bin/env python3
"""The text colours of Nizho's light and dark schemes can be read: at least 4.5:1 (WCAG 1.4.3) on both backgrounds
of every part a KDE app draws. Run: python3 -I scripts/test-colour-schemes.py"""
import configparser
import importlib.util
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

    def test_text_on_the_bar_and_its_popups_can_be_read(self):
        """Plasma's own style colours, as the image makes them from Breeze's (values of Plasma 6.7)."""
        spec = importlib.util.spec_from_file_location("text_colours", DESKTOP / "plasma-style/text-colours.py")
        style = importlib.util.module_from_spec(spec)
        spec.loader.exec_module(style)
        breeze = {
            "NizhoLight": ({"Window": ("239,240,241", "227,229,231"), "Header": ("222,224,226", "239,240,241"),
                            "Header][Inactive": ("239,240,241", "227,229,231"), "View": ("255,255,255", "247,247,247"),
                            "Tooltip": ("247,247,247", "239,240,241")},
                           {"Normal": "35,38,41", "Inactive": "112,125,138", "Link": "41,128,185", "Negative": "218,68,83",
                            "Neutral": "246,116,0", "Positive": "39,174,96", "Visited": "155,89,182"}),
            "Nizho": ({"Window": ("32,35,38", "41,44,48"), "Header": ("41,44,48", "32,35,38"),
                       "Header][Inactive": ("32,35,38", "41,44,48"), "View": ("20,22,24", "29,31,34"),
                       "Tooltip": ("41,44,48", "32,35,38")},
                      {"Normal": "252,252,252", "Inactive": "161,169,177", "Link": "29,153,243", "Negative": "218,68,83",
                       "Neutral": "246,116,0", "Positive": "39,174,96", "Visited": "155,89,182"}),
        }
        for name, (grounds, text) in breeze.items():
            theirs = "".join(f"[Colors:{part}]\nBackgroundNormal={a}\nBackgroundAlternate={b}\n"
                             + "".join(f"Foreground{k}={v}\n" for k, v in text.items()) + "\n" for part, (a, b) in grounds.items())
            theirs += "[Colors:Selection]\nBackgroundNormal=61,174,233\nForegroundNormal=255,255,255\n"
            made = style.readable(theirs, (DESKTOP / f"{name}.colors").read_text())
            self.assertNotIn("61,174,233", made, "the widgets then ignore the user's accent")
            for part, colours in style.parts(made).items():
                for key in (k for k in colours if k.startswith("Foreground") and "Selection" not in part):
                    for ground in ("BackgroundNormal", "BackgroundAlternate"):
                        with self.subTest(style=name, part=part, text=key, ground=ground):
                            self.assertGreaterEqual(round(contrast(colours[key], colours[ground]), 2), 4.5)
            if name == "Nizho":
                self.assertIn("ForegroundPositive=39,174,96", made)   # it could be read: left alone
        image = (DESKTOP.parent / "Containerfile").read_text()
        self.assertIn("/tmp/text-colours.py /usr/share/plasma/desktoptheme/breeze-$v/colors /usr/share/color-schemes/$scheme.colors > $d/colors", image)


if __name__ == "__main__":
    unittest.main()
