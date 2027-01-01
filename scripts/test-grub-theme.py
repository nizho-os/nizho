#!/usr/bin/env python3
"""The start menu's theme: nothing cut off, no words left behind, every file GRUB asks for, offline.

    python3 -I scripts/test-grub-theme.py

When the countdown ends GRUB clears its terminal window, then reads the kernel and the initramfs. What
the theme draws outside that window stays on screen all that time: a Nokia showed "Starting the
selected system in 0 s" for 15 s (23 December). This works out where the theme puts things on common
screens, the way GRUB 2.12 does. It does not draw the pictures (make-theme.py checks those itself, in the
image build) and does not start GRUB.
"""
import contextlib
import importlib.util
import io
import re
import shutil
import subprocess
import sys
import tempfile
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
    k = theme.SETS[service.pick_set(screen)[0]][0]
    clock, picture = round(314 * k), round(600 * k)
    return k, picture, parse(theme.theme_text(k, lines, clock, picture))


def contrast(a, b):
    """WCAG contrast of two "#rrggbb" colours."""
    def light(c):
        parts = [int(c[i:i + 2], 16) / 255 for i in (1, 3, 5)]
        r, g, b = (v / 12.92 if v <= 0.04045 else ((v + 0.055) / 1.055) ** 2.4 for v in parts)
        return 0.2126 * r + 0.7152 * g + 0.0722 * b
    hi, lo = sorted((light(a), light(b)), reverse=True)
    return (hi + 0.05) / (lo + 0.05)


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

    def test_the_technical_name_shows_on_every_line(self):
        # Approved 24 December (17-start-menu/01 and 02): the small name stands on every line, light on the chosen
        # one and dim on the others, 835 pixels from the left of a 1920 wide screen. It is also all that is left of
        # a line whose picture is missing or damaged, so it must be readable on the black ground by itself.
        for (w, h), n, (k, picture, (top, parts)) in each([5]):
            with self.subTest(screen=(w, h)):
                menu = parts["boot_menu"]
                self.assertEqual(top["desktop-color"], "#000000")
                self.assertGreaterEqual(contrast(menu["item_color"], "#000000"), 4.5, "a line that is not chosen cannot be read")
                self.assertGreater(contrast(menu["selected_item_color"], "#000000"), contrast(menu["item_color"], "#000000") + 3,
                                   "the chosen line does not stand out")
                # GRUB starts the title this far right of the margin (gui_list.c: the boxes' left edge, icon_width, item_icon_space).
                start = round(theme.MARGIN * k) + int(menu["icon_width"]) + int(menu["item_icon_space"])
                self.assertLessEqual(abs(start / k - 835 / 1.5), 1, "not where the approved picture has it")
                # The longest title this program writes fits on the line, in GRUB's own letters and in ours.
                self.assertLess(start + max(8, round(0.62 * theme.title_size(k))) * len("Nizho 0.1.0-dp1, previous version"), w)
                self.assertLessEqual(len("Nizho 0.1.0-dp1, basic graphics"), len("Nizho 0.1.0-dp1, previous version"))
        self.assertEqual((theme.TITLE, theme.DIM), (556, "#8C9993"))

    def test_nothing_lies_under_the_titles(self):
        # A bar under the titles (there until 29 December) would show on every line now. make-theme.py checks the
        # drawn files in the image build; this is the same promise without drawing.
        source = (HERE / "make-theme.py").read_text()
        boxes = source.split("    def boxes(self):")[1].split("    def pictures(self):")[0]
        self.assertEqual(boxes.count(".rectangle("), 1, "only the white plate of the chosen line is drawn into a box")
        self.assertIn('assert not np.asarray(Image.open(f"{self.out}/off_{piece}.png"))[..., 3].any()', source)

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
        for box in ("on", "off"):       # nine() cuts these: a fixed left, top and bottom, no right piece
            self.assertEqual({n[len(box) + 1:] for n in names if n.startswith(box + "_")}, {"nw", "n", "w", "c", "sw", "s"})
        self.assertEqual(re.search(r"for nizho_f in ([\d ]+); do", MENU)[1].split(), [str(n) for n in theme.DOWN])
        self.assertLess(MENU.rindex("set nizho_whole=n; fi"), MENU.index("terminal_output gfxterm"))

    def grub(self, boot, lockdown="y", graphics=True, windows=True, choose=False, default="saved", note=""):
        """What 12_nizho_menu.cfg does with this /boot, one line for each thing it does. GRUB's language is close enough
        to a shell's to run it in one; test-grub-menu-order.py and the image build ask GRUB's own checker."""
        script = re.sub(r"\bset (?=\w+=)", "", MENU).replace("($root)", "$root")
        stubs = f"""root='{boot}'; prefix="$root/grub2"; lockdown={lockdown}; theme=; windows=; nizho_custom_listed=; default={default}; nizho_next={note}; saved_entry=1; fallback=
            insmod() {{ :; }}; loadfont() {{ echo font; }}; terminal_output() {{ {str(graphics).lower()}; }}
            search() {{ {"windows=hd0,gpt1" if windows else "false"}; }}; chainloader() {{ echo "starts $root $1"; }}
            menuentry() {{ echo "line $1"; }}; save_env() {{ echo "saved $1=${{!1}}"; }}; blscfg() {{ sed -n "s/^title /line /p" "$1"; }}
            """
        ends = """
            echo "theme=${theme##*/} $timeout_style $timeout listed=$nizho_custom_listed"
            echo "default=$default saved_entry=$saved_entry fallback=$fallback"
            """ + ("chosen\n" if choose else "")
        r = subprocess.run(["bash", "-euc", stubs + script + ends], capture_output=True, text=True, timeout=20)
        self.assertEqual((r.returncode, r.stderr), (0, ""))
        return r.stdout.split("\n")[:-1]

    # The words of custom.cfg as the installer writes it; the line's own commands wait in chosen() until it is picked.
    WINDOWS = re.sub(r"( menuentry .*) \{", r"\1; chosen() {", re.sub(r"\bset (?=\w+=)", "", (HERE.parents[1] / "nizho-install/src/apply.rs")
                     .read_text().split('const WINDOWS_ENTRY: &str = "', 1)[1].split('\n";', 1)[0])) + "\n"
    STARTS = "default=saved saved_entry=1 fallback="

    def computer(self, top):
        """A /boot with two versions, Windows and every file the block looks for. Returns those files."""
        boot = Path(top)
        folder, entries = boot / "grub2/themes/nizho-start", boot / "loader/entries"
        names = re.search(r"for nizho_f in (background .*?); do", MENU)[1].split()
        needed = [folder / f"{n}.png" for n in names] + [folder / f"theme-{n}.txt" for n in theme.DOWN] + [entries / "nizho-named"]
        for f in needed + [folder / "sans.pf2", entries / "ostree-1.conf", entries / "ostree-2.conf"]:
            f.parent.mkdir(parents=True, exist_ok=True)
            f.write_text("x")
        (boot / "grub2/custom.cfg").write_text(self.WINDOWS)
        return needed

    def test_with_anything_missing_the_plain_menu_comes_and_the_countdown_runs(self):
        windows = "line Windows Boot Manager"
        plain = [windows, "theme= menu 5 listed=1", self.STARTS]
        ribbon = [windows, "theme=theme-4.txt menu 5 listed=1", self.STARTS]
        with tempfile.TemporaryDirectory() as t:
            needed = self.computer(t)
            self.assertEqual(self.grub(t), ribbon, "two versions, Windows, firmware settings")
            # A font file is asked for only without Secure Boot: with it GRUB would print a line about each.
            self.assertEqual(self.grub(t, lockdown="n"), ["font"] + ribbon)
            self.assertEqual(self.grub(t, graphics=False), plain)
            for f in needed:
                with self.subTest(f=f.name):
                    f.write_text("")
                    self.assertEqual(self.grub(t), plain)
                    f.unlink()
                    self.assertEqual(self.grub(t), plain)
                    f.write_text("x")
            self.assertEqual(self.grub(t), ribbon)

    def test_basic_graphics_comes_below_the_versions_and_windows(self):
        windows, theme_words, text_words = "line Windows Boot Manager", "line Nizho 1.0, basic graphics", "line Start with basic graphics (if the screen stays black)"
        with tempfile.TemporaryDirectory() as t:
            needed, copies = self.computer(t), Path(t) / "loader/entries/nizho-basic"
            copies.mkdir()
            for f, words in (("basic-graphics.conf", theme_words), ("basic-graphics-text.conf", text_words)):
                (copies / f).write_text(words.replace("line", "title", 1) + "\nlinux /k\n")
            self.assertEqual(self.grub(t), [windows, theme_words, "theme=theme-5.txt menu 5 listed=1", self.STARTS])
            self.assertEqual(self.grub(t, windows=False), [theme_words, "theme=theme-4.txt menu 5 listed=1", self.STARTS])
            self.assertEqual(self.grub(t, graphics=False), [windows, text_words, "theme= menu 5 listed=1", self.STARTS])
            needed[0].write_text("")
            self.assertEqual(self.grub(t), [windows, text_words, "theme= menu 5 listed=1", self.STARTS])
            needed[0].write_text("x")
            # Going back by itself starts the second line, whatever that is: it must never be this one.
            back = self.STARTS.replace("saved ", "1 ", 1)
            self.assertEqual(self.grub(t, windows=False, default="1")[0], theme_words, "two versions: it is the third line")
            (Path(t) / "loader/entries/ostree-1.conf").unlink()
            self.assertEqual(self.grub(t, windows=False), [theme_words, "theme=theme-3.txt menu 5 listed=1", self.STARTS])
            self.assertEqual(self.grub(t, windows=False, default="1"), ["theme=theme-2.txt menu 5 listed=1", back])
            self.assertEqual(self.grub(t, default="1"), [windows, theme_words, "theme=theme-4.txt menu 5 listed=1", back])
            # Damaged notes (grubenv): GRUB knows no default and takes the first line.
            self.assertEqual(self.grub(t, windows=False, default="")[-1], self.STARTS.replace("saved ", " ", 1))
            # Emptied by a power cut, or gone because ostree has written the entries again: no line, no error.
            for gone in (lambda: (copies / "basic-graphics.conf").write_text(""), lambda: shutil.rmtree(copies)):
                gone()
                self.assertEqual(self.grub(t, windows=False), ["theme=theme-2.txt menu 5 listed=1", self.STARTS])

    def test_a_note_starts_basic_graphics_once_and_never_against_greenboot(self):
        with tempfile.TemporaryDirectory() as t:
            self.computer(t)
            copies = Path(t) / "loader/entries/nizho-basic"
            copies.mkdir()
            for f in ("basic-graphics", "basic-graphics-text"):
                (copies / f"{f}.conf").write_text("title x\nlinux /k\n")
            def start(**how):
                out = self.grub(t, windows=False, **how)
                return out[-1].split()[0], "saved nizho_next=" in out
            self.assertEqual(start(note="basic"), ("default=basic-graphics", True))
            self.assertEqual(start(note="basic", graphics=False), ("default=basic-graphics-text", True))
            self.assertEqual(start(), ("default=saved", False), "no note: nothing is written")
            self.assertEqual(start(note="basic", default="1"), ("default=1", True), "greenboot goes back: the note is only taken away")
            self.assertEqual(start(note="other"), ("default=saved", True))
            shutil.rmtree(copies)
            self.assertEqual(start(note="basic"), ("default=saved", True), "no such line: a normal start, and no note left")

    def test_windows_is_shown_and_starts_only_when_it_is_there(self):
        with tempfile.TemporaryDirectory() as t:
            self.computer(t)
            self.assertEqual(self.grub(t, choose=True)[-1], "starts hd0,gpt1 /EFI/Microsoft/Boot/bootmgfw.efi")
            self.assertEqual(self.grub(t, windows=False), ["theme=theme-3.txt menu 5 listed=1", self.STARTS])
            (Path(t) / "grub2/custom.cfg").unlink()
            self.assertEqual(self.grub(t), ["theme=theme-3.txt menu 5 listed=", self.STARTS])

    def test_the_block_does_not_choose_what_starts(self):
        # greenboot's counter, the saved entry and the order belong to the other blocks of grub.cfg.
        self.assertEqual(set(re.findall(r"\bset (\w+)=", MENU)), {"timeout_style", "timeout", "theme", "gfxmode", "gfxpayload", "nizho_dir",
                                                                   "nizho_whole", "nizho_lines", "nizho_custom_listed", "nizho_basic", "nizho_id", "nizho_once", "nizho_next", "default"})
        code = [line.strip() for line in MENU.splitlines() if line.strip() and not line.strip().startswith("#")]
        words = {part.split()[0] for line in code for part in re.sub(r"(^| )(if|then|do) ", " ; ", line).split(";") if part.split()}
        self.assertEqual(words, {"set", "[", "then", "fi", "for", "do", "done", "insmod", "loadfont", "terminal_output", "source", "blscfg", "save_env"})
        self.assertEqual(re.findall(r"(?m)^ *(blscfg .*)", MENU), ['blscfg "$nizho_basic/$nizho_id.conf"'], "the versions are listed by 10_blscfg.cfg")
        # One exception: the person asked for one start with basic graphics (system/nizho-picture-guard).
        self.assertEqual(re.findall(r".*\bset default=.*", MENU), ['    if [ "$default" != "1" ]; then set default="$nizho_id"; fi'])
        self.assertEqual(re.findall(r"\bsave_env .*", MENU), ["save_env nizho_next"])

    def test_a_damaged_file_is_seen_and_written_again(self):
        # The block cannot tell a damaged file from a good one. In the VM (25 December) GRUB showed its plain menu with damaged
        # pictures. The next
        # run of the program reads every file and puts it right: whatever GRUB looks for, and at any size.
        with tempfile.TemporaryDirectory() as t:
            src, boot = Path(t) / "src/1080", Path(t) / "boot"
            files = [f.relative_to(boot / "grub2/themes/nizho-start") for f in self.computer(boot) if f.suffix in (".png", ".txt")] + [Path("sans.pf2")]
            shutil.rmtree(boot / "grub2/themes")
            for f in files:
                (src / f).parent.mkdir(parents=True, exist_ok=True)
                (src / f).write_bytes(f"{f} as drawn ".encode() * 40)
            kept, service.settle = service.settle, lambda boot: None        # needs root
            self.addCleanup(setattr, service, "settle", kept)
            with contextlib.redirect_stdout(io.StringIO()):
                self.assertTrue(service.install_theme(str(boot / "grub2"), str(src.parent), "1080"))
                for f in files:
                    here, good = boot / "grub2/themes/nizho-start" / f, (src / f).read_bytes()
                    for bad in (good[:-1], good[:7], b"\0" * len(good), good + b"x"):
                        here.write_bytes(bad)
                        self.assertTrue(service.install_theme(str(boot / "grub2"), str(src.parent), "1080"))
                        self.assertEqual(here.read_bytes(), good, f)

    def test_the_image_build_asks_grubs_own_checker(self):
        build = (HERE.parents[1] / "Containerfile").read_text()
        copied = build.index("COPY desktop/grub-theme-nizho/41_custom.cfg ")
        check = build.index("for f in 12_nizho_menu 41_custom; do grub2-script-check /usr/lib/bootupd/grub2-static/configs.d/$f.cfg || exit 1; done")
        self.assertLess(copied, check)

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
        self.assertEqual({c for c, (_, say) in theme.LINES.items() if "Your files stay." in say}, {c for c in theme.LINES if c.startswith("nizho-")} - {"nizho-basic"})

    def test_every_icon_and_its_licence_are_in_the_folder(self):
        for name in theme.ICONS.values():
            self.assertIn("<svg", (HERE / "icons" / f"{name}.svg").read_text())
        self.assertIn("Phosphor Icons", (HERE / "icons" / "PHOSPHOR-LICENSE.txt").read_text())


if __name__ == "__main__":
    unittest.main(verbosity=1)
