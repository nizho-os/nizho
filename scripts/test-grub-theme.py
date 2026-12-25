#!/usr/bin/env python3
"""The start menu's theme: nothing cut off, no words left behind, every file GRUB asks for, offline.

    python3 -I scripts/test-grub-theme.py

When the countdown ends GRUB clears its terminal window, then reads the kernel and the initramfs. What
the theme draws outside that window stays on screen all that time: a Nokia showed "Starting the
selected system in 0 s" for 15 s (23 December). This works out where the theme puts things on common
screens, the way GRUB 2.12 does. It does not draw the pictures (make-theme.py checks those itself, in the
image build) and does not start GRUB.
"""
import importlib.util
import re
import sys
import types
import unittest
from importlib.machinery import SourceFileLoader
from pathlib import Path

HERE = Path(__file__).resolve().parent.parent / "desktop" / "grub-theme-nizho"
MENU = (HERE / "12_nizho_menu.cfg").read_text()


def load(name, stubs=()):
    """A module of ours by file name. The drawing libraries are not needed for the numbers."""
    for stub in stubs:
        sys.modules.setdefault(stub, types.ModuleType(stub))
    for part in ("Image", "ImageDraw", "ImageFont"):
        if "PIL" in stubs:
            setattr(sys.modules["PIL"], part, None)
    loader = SourceFileLoader(name.replace("-", "_").replace(".", "_"), str(HERE / name))
    spec = importlib.util.spec_from_loader(loader.name, loader)
    module = importlib.util.module_from_spec(spec)
    loader.exec_module(module)
    return module


sys.dont_write_bytecode = True
theme, service = load("make-theme.py", ("numpy", "PIL")), load("nizho-grub-theme")
SCREENS = [(1024, 768), (1280, 720), (1366, 768), (1280, 800), (1440, 900), (1600, 900), (1920, 1080), (1920, 1200), (2560, 1080),
           (2160, 1440), (2256, 1504), (2560, 1440), (2560, 1600), (2880, 1800), (3440, 1440), (3840, 2160), (3840, 2400)]


def length(value, whole):
    """'20%+150', '100%-96' or '16' in pixels."""
    total = 0
    for sign, number, percent in re.findall(r"([+-]?)(\d+)(%?)", value):
        n = whole * int(number) // 100 if percent else int(number)
        total += -n if sign == "-" else n
    return total


def parse(text):
    text = re.sub(r"(?m)^\s*#.*$", "", text)
    top = dict(re.findall(r'(?m)^([a-z-]+):\s*"([^"]*)"', text))
    parts = {kind: dict((k, v.strip('"')) for k, v in re.findall(r'(\w+)\s*=\s*("[^"]*"|\S+)', body))
             for kind, body in re.findall(r"\+\s*(\w+)\s*\{(.*?)\}", text, re.S)}
    return top, parts


def layout(screen, lines):
    k, _, _, title = theme.SETS[service.pick_set(screen)[0]]
    clock, picture = round(314 * k), round(1700 * k)
    return k, picture, parse(theme.theme_text(k, title, lines, clock, picture))


def each(lines=theme.DOWN):
    for screen in SCREENS:
        for n in lines:
            yield screen, n, layout(screen, n)


class Layout(unittest.TestCase):
    def test_no_word_is_left_while_the_system_loads(self):
        for (w, h), n, (k, _, (top, parts)) in each():
            with self.subTest(screen=(w, h), lines=n):
                self.assertEqual(sorted(parts), ["boot_menu", "image", "progress_bar"])
                self.assertEqual((top["terminal-left"], top["terminal-top"], top["terminal-width"]), ("0", "0", "100%"))
                foot = length(top["terminal-height"], h)
                self.assertGreaterEqual(w, 80 * 8 + 6, "GRUB would move the window")
                self.assertGreaterEqual(foot, 24 * 16 + 6, "GRUB would move the window")
                menu, clock, keys = parts["boot_menu"], parts["progress_bar"], parts["image"]
                self.assertLessEqual(length(menu["top"], h) + length(menu["height"], h), foot + 1)
                self.assertLess(length(clock["top"], h) + int(clock["height"]), length(menu["top"], h) + 20 * k)
                self.assertLess(int(keys["left"]) + 360 * k, length(clock["left"], w), "the key help and the countdown overlap")

    def test_every_line_the_file_is_for_is_shown_without_scrolling(self):
        for (w, h), n, (k, _, (_, parts)) in each():
            menu = parts["boot_menu"]
            step = int(menu["item_height"]) + int(menu["item_spacing"])
            room = length(menu["height"], h) + int(menu["item_spacing"]) - round(20 * k) - round(44 * k)
            with self.subTest(screen=(w, h), lines=n):
                self.assertGreaterEqual(room // step, n)

    def test_the_title_shows_only_on_the_chosen_line(self):
        for (w, h), n, (k, picture, (top, parts)) in each([5]):
            title = theme.SETS[service.pick_set((w, h))[0]][3] - theme.MARGIN
            menu = parts["boot_menu"]
            self.assertEqual(menu["item_color"], "#000000")
            self.assertEqual(top["desktop-color"], "#000000")
            self.assertNotEqual(menu["selected_item_color"], "#000000")
            # GRUB puts the title this far right of the margin: inside the picture, whose black hides the grey bar.
            self.assertEqual(int(menu["icon_width"]) + int(menu["item_icon_space"]), round(title * k))
            self.assertLess(round(title * k), picture)
            # The longest title this program writes fits on the line.
            self.assertLess(round((title + theme.MARGIN) * k) + 8 * len("Nizho 0.1.0-dp1, previous version"), w)

    def test_no_font_is_needed(self):
        # With Secure Boot GRUB refuses font files: a font for the window could also move it.
        self.assertNotIn("terminal-font", theme.THEME)
        load_line = MENU.index("loadfont ")
        self.assertLess(MENU.index('if [ "$lockdown" != "y" ]'), load_line)
        self.assertEqual(MENU.count("loadfont "), 1)


class Files(unittest.TestCase):
    def test_grub_looks_for_every_file_before_it_uses_the_theme(self):
        names = re.search(r"for nizho_f in (background .*?); do", MENU)[1].split()
        icons = {n[6:] for n in names if n.startswith("icons/")}
        self.assertEqual(icons, set(theme.LINES), "a picture GRUB does not look for, or one that is not drawn")
        for used in re.findall(r'"(\w+?)(\.png|_\*\.png)"', theme.THEME):
            self.assertTrue([n for n in names if n == used[0] or (used[1] != ".png" and n.startswith(used[0] + "_"))], used)
        self.assertEqual(re.search(r"for nizho_f in ([\d ]+); do", MENU)[1].split(), [str(n) for n in theme.DOWN])
        self.assertLess(MENU.rindex("set nizho_whole=n; fi"), MENU.index("terminal_output gfxterm"))

    def test_the_service_picks_sets_as_they_were_drawn(self):
        self.assertEqual({name: (narrow or 1024, wide) for name, _, narrow, wide, _ in service.SCREENS},
                         {name: s[1:3] for name, s in theme.SETS.items()})
        for (w, h), want in {(1366, 768): "720", (1280, 1024): "720", (1920, 1080): "1080", (1920, 1200): "1080", (2560, 1600): "1440",
                             (3840, 2160): "1440", (1080, 1920): "720"}.items():
            name, modes = service.pick_set((w, h))
            self.assertEqual((name, modes.split(",")[0]), (want, f"{w}x{h}"))
        # Every size GRUB may use is one the set was drawn for, also on screens no set fits.
        for screen in SCREENS + [(3840, 1080), (5120, 1440), (5120, 2880), (1080, 1920)]:
            name, modes = service.pick_set(screen)
            for w, h in (map(int, m.split("x")) for m in modes.split(",")):
                self.assertTrue(theme.SETS[name][1] <= w <= theme.SETS[name][2], (screen, w, h))
                self.assertEqual(service.pick_set((w, h))[0], name)
        self.assertNotIn("5120x1440", service.pick_set((5120, 1440))[1])

    def test_grub_never_picks_a_size_itself(self):
        self.assertNotIn("gfxmode=auto", MENU)
        self.assertEqual(len(service.GFXMODE.findall(MENU)), 1)

    def test_the_words_say_no_more_than_is_true(self):
        for name, say in theme.LINES.values():
            self.assertNotRegex(f"{name} {say}", r"(?i)secure|protected|safe|100 ?%|cannot|never")
        self.assertEqual({c for c, (_, say) in theme.LINES.items() if "Your files stay." in say}, {c for c in theme.LINES if c.startswith("nizho-")})

    def test_every_icon_and_its_licence_are_in_the_folder(self):
        for name in theme.ICONS.values():
            self.assertIn("<svg", (HERE / "icons" / f"{name}.svg").read_text())
        self.assertIn("Phosphor Icons", (HERE / "icons" / "PHOSPHOR-LICENSE.txt").read_text())


if __name__ == "__main__":
    unittest.main(verbosity=1)
