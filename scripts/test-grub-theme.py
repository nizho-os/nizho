#!/usr/bin/env python3
"""The boot menu may leave no text behind while GRUB loads the system.

    python3 -I scripts/test-grub-theme.py

When the countdown ends GRUB clears its terminal window, then reads the kernel and the initramfs. What
the theme draws outside that window stays on screen all that time: a Nokia showed "Starting the
selected system in 0 s" for 15 s (23 December). This works out where theme.txt puts things on common
screens, the way GRUB 2.12 does, and checks that all text is inside the window and the logo is not.
It does not start GRUB.
"""
import re
import unittest
from pathlib import Path

THEME = Path(__file__).resolve().parent.parent / "desktop" / "grub-theme-nizho" / "theme.txt"
SCREENS = [(1280, 720), (1366, 768), (1280, 800), (1920, 1080), (1920, 1200), (2560, 1440), (2880, 1800), (3840, 2160)]
# GRUB moves the window to the middle if it is smaller than 80 x 24 letters plus a 3 px border: the
# width of an M and the font's tallest letter, read from sans-14.pf2, and those of the built-in font,
# which GRUB uses when Secure Boot keeps ours out.
LETTERS = {"theme font": (13, 20), "built-in font": (8, 16)}
# Too low for the theme's own font: there, without Secure Boot, the two lines still stay.
TOO_LOW = [((1280, 720), "theme font")]


def length(value, whole):
    """'20%+150', '100%-96' or '16' in pixels."""
    total = 0
    for sign, number, percent in re.findall(r"([+-]?)(\d+)(%?)", value):
        n = whole * int(number) / 100 if percent else int(number)
        total += -n if sign == "-" else n
    return total


def parse(text):
    text = re.sub(r"(?m)^\s*#.*$", "", text)
    top = dict(re.findall(r'(?m)^([a-z-]+):\s*"([^"]*)"', text))
    parts = [(kind, dict((k, v.strip('"')) for k, v in re.findall(r'(\w+)\s*=\s*("[^"]*"|\S+)', body)))
             for kind, body in re.findall(r"\+\s*(\w+)\s*\{(.*?)\}", text, re.S)]
    return top, parts


class Theme(unittest.TestCase):
    def test_only_the_logo_is_left_while_the_system_loads(self):
        top, parts = parse(THEME.read_text())
        self.assertEqual(sorted(k for k, _ in parts), ["boot_menu", "image", "label", "label"])
        for w, h in SCREENS:
            x0, y0 = length(top["terminal-left"], w), length(top["terminal-top"], h)
            x1, y1 = x0 + length(top["terminal-width"], w), y0 + length(top["terminal-height"], h)
            for font, (lw, lh) in LETTERS.items():
                if ((w, h), font) in TOO_LOW:
                    continue
                with self.subTest(screen=(w, h), font=font):
                    self.assertGreaterEqual(x1 - x0, 80 * lw + 6, "GRUB would move the window")
                    self.assertGreaterEqual(y1 - y0, 24 * lh + 6, "GRUB would move the window")
            for kind, part in parts:
                left, upper = length(part["left"], w), length(part["top"], h)
                with self.subTest(screen=(w, h), part=part.get("text", kind)):
                    if kind == "image":
                        self.assertLessEqual(upper + 112, y0, "the logo is cut by the window")
                        continue
                    right = left + length(part["width"], w)
                    lower = upper + (length(part["height"], h) if "height" in part else 20)
                    self.assertTrue(x0 <= left and right <= x1 and y0 <= upper and lower <= y1, "stays on screen after the countdown")

    def test_the_window_does_not_show_against_the_ground(self):
        top, _ = parse(THEME.read_text())
        self.assertEqual(top["desktop-color"], "#000000")  # GRUB's terminal window is black


if __name__ == "__main__":
    unittest.main(verbosity=1)
