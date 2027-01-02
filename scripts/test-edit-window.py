#!/usr/bin/env python3
"""Drive the real nizho-edit window (no screen needed) and check what it saves.

Each test opens the window offscreen, replays pointer and key events through its
test hook (NIZHO_EDIT_EVENTS), saves with Enter, and checks the file nizho-convert
makes next to the original. The window must not print any QML warning.

Needs a built nizho-edit: set NIZHO_EDIT to its path (CMake builds it in
convert/edit). Without one, the tests are skipped. The player's own test is built with
-DNIZHO_EDIT_TESTS=ON: set NIZHO_EDIT_PLAYER_TEST to its path (tst_player). Needs ffmpeg and Pillow, like
scripts/test-nizho-convert.py. Run: NIZHO_EDIT=/path/to/nizho-edit python3 scripts/test-edit-window.py
"""

import os
from pathlib import Path
import shlex
import shutil
import subprocess
import sys
import tempfile
import threading
import time
import unittest

ROOT = Path(__file__).resolve().parent.parent
EDIT = os.environ.get("NIZHO_EDIT", "")
CONVERT = ROOT / "convert" / "nizho-convert"
# The only line a window may print: Qt Multimedia names its FFmpeg when Play looks for a sound card.
# Anything else on stderr (a QML warning, an audio-device error) fails the test.
ALLOWED = ("qt.multimedia.ffmpeg: Using Qt multimedia with FFmpeg",)


def ready():
    return EDIT and Path(EDIT).is_file() and os.access(EDIT, os.X_OK)


@unittest.skipUnless(ready(), "set NIZHO_EDIT to a built nizho-edit to run these")
class EditWindowTest(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.dir = Path(self.tmp.name)
        self.bin = self.dir / "bin"
        self.bin.mkdir()
        (self.bin / "nizho-convert").symlink_to(CONVERT)
        (self.dir / "config").mkdir()
        # No window here talks to the person's own desktop.
        self.env = dict(os.environ, PATH=f"{self.bin}:{os.environ['PATH']}", QT_QPA_PLATFORM="offscreen",
                        QT_FORCE_STDERR_LOGGING="1", NIZHO_CONVERT_QUIET="1", XDG_CONFIG_HOME=str(self.dir / "config"),
                        HOME=str(self.dir / "config"),         # so the colours are Nizho's, not those of this computer
                        XDG_RUNTIME_DIR=str(self.dir), DBUS_SESSION_BUS_ADDRESS=f"unix:path={self.dir}/no-bus")

    def tearDown(self):
        self.tmp.cleanup()

    def run_window(self, tool, path, events, extra=(), says=()):
        env = dict(self.env, NIZHO_EDIT_EVENTS=events,
                   # The screenshot hook also closes a window that is left with nothing to save.
                   NIZHO_EDIT_SCREENSHOT=str(self.dir / "config" / "last.png"))
        done = subprocess.run([EDIT, tool, str(path), *extra], env=env, capture_output=True, text=True, timeout=120)
        noise = [l for l in done.stderr.splitlines() if l.strip() and not l.startswith(ALLOWED)]
        self.assertEqual(noise, list(says), "the window printed to stderr")
        return done

    def wait_for(self, name, seconds=60):
        """nizho-convert runs on after the window closes; wait for its file."""
        end = time.time() + seconds
        while time.time() < end:
            found = [p for p in self.dir.iterdir() if name in p.name]
            if found and all(p.stat().st_size > 0 for p in found):
                time.sleep(0.5)
                return found
            time.sleep(0.3)
        self.fail(f"no file with '{name}' was saved; have {sorted(p.name for p in self.dir.iterdir())}")

    def crop_geometry(self):
        """Where the crop box is in the last screenshot: its accent-coloured frame, left of the side panel."""
        from PIL import Image
        with Image.open(self.dir / "config" / "last.png") as im:
            rgb = im.convert("RGB")
            w, h = rgb.size
            xs, ys = [], []
            for y in range(80, h - 160):
                for x in range(0, w - 290):
                    r, g, b = rgb.getpixel((x, y))
                    if abs(r - 0x4D) < 12 and abs(g - 0xB4) < 12 and abs(b - 0x91) < 12:
                        xs.append(x); ys.append(y)
        self.assertTrue(xs, "the crop box was not found on screen")
        left, right, top, bottom = min(xs), max(xs), min(ys), max(ys)
        return {"right": right - 3, "middle": (top + bottom) // 2, "half": (right - left) // 2}

    def picture(self):
        from PIL import Image
        path = self.dir / "photo.png"
        Image.new("RGB", (800, 500), (255, 255, 255)).save(path)
        return path

    def sound(self):
        path = self.dir / "talk.mp3"
        subprocess.run(["ffmpeg", "-loglevel", "error", "-f", "lavfi", "-i", "sine=frequency=300:duration=6", str(path)],
                       check=True)
        return path

    def test_an_open_window_follows_the_switch_between_light_and_dark(self):
        from PIL import Image
        config = self.dir / ".config"
        config.mkdir()
        self.env["HOME"] = str(self.dir)
        # The last choice in Nizho Settings: old by now, the colours were changed in System Settings.
        (config / "nizho-look").write_text("dark\n")
        colours = {"light": "246,247,249", "dark": "23,25,29"}

        def switch(look):
            (config / "new").write_text(f"[Colors:Window]\nBackgroundNormal={colours[look]}\n")
            os.replace(config / "new", config / "kdeglobals")   # as KDE writes it
        src = self.picture()
        for first, then in (("light", "light"), ("dark", "light"), ("light", "dark")):
            with self.subTest(first=first, then=then):
                switch(first)
                later = threading.Timer(1.5, switch, [then])
                later.start()
                self.run_window("crop", src, ";".join(["m 5 5"] * 90))
                later.join()
                with Image.open(self.dir / "config" / "last.png") as im:
                    panel = im.convert("RGB").getpixel((3, im.height - 3))
                self.assertEqual(panel, {"light": (0xFF, 0xFF, 0xFF), "dark": (0x23, 0x27, 0x2E)}[then])

    # What each tool counts as work, and the untouched window.
    STROKE = "p 150 300;m 250 320;m 350 300;m 450 320;r 450 320"
    BOX = "p 200 250;m 300 300;m 360 340;r 360 340"
    WORK = {"crop": "p 112 590;r 112 590", "redact": BOX, "annotate": STROKE, "background": "p 34 573;r 34 573",
            "trim": "p 60 250;m 90 250;m 200 250;r 200 250", "split": "p 200 250;r 200 250",
            "bleep": "p 200 250;m 260 250;m 320 250;r 320 250"}
    LEAVE = {"Escape": "k esc", "the window's X": "close", "Cancel": "p 547 688;r 547 688"}

    def after(self, tool, path, events):
        """The window after these events: "closed", "asks" (the question is there) or "open"."""
        from PIL import Image
        shot = self.dir / "config" / "last.png"
        shot.unlink(missing_ok=True)
        self.run_window(tool, path, events)
        if not shot.exists():
            return "closed"
        with Image.open(shot) as im:                                       # the question dims what is behind it
            return "open" if im.convert("RGB").getpixel((3, im.height - 3)) == (0x23, 0x27, 0x2E) else "asks"

    def files(self):
        return sorted(p.name for p in self.dir.iterdir() if p.is_file())

    def test_an_untouched_window_closes_without_a_question(self):
        for tool in self.WORK:
            src = self.sound() if tool in ("trim", "split", "bleep") else self.picture()
            for way, events in list(self.LEAVE.items())[:2]:
                with self.subTest(tool=tool, way=way):
                    self.assertEqual(self.after(tool, src, events), "closed")
            src.unlink()

    def test_work_is_not_thrown_away_without_a_question(self):
        for tool, work in self.WORK.items():
            src = self.sound() if tool in ("trim", "split", "bleep") else self.picture()
            with self.subTest(tool=tool):
                self.assertEqual(self.after(tool, src, work), "open")
                for way in ("k esc", "close"):
                    self.assertEqual(self.after(tool, src, f"{work};{way}"), "asks", way)
            src.unlink()
        self.assertEqual(self.after("annotate", self.picture(), f"{self.STROKE};{self.LEAVE['Cancel']}"), "asks")
        self.assertEqual(self.files(), ["photo.png"])

    def test_the_question_and_its_answers(self):
        src, work = self.picture(), self.STROKE
        keep, drop = "p 648 395;r 648 395", "p 497 395;r 497 395"
        for name, answer, then in (("Escape twice", "k esc", "open"), ("Enter is on Keep editing", "k enter", "open"),
                                   ("Keep editing", keep, "open"), ("the X again", "close", "asks"),
                                   ("a click beside it", "p 200 200;r 200 200", "asks"), ("undo reaches nothing", "k undo", "asks"),
                                   ("Close without saving", drop, "closed")):
            with self.subTest(answer=name):
                self.assertEqual(self.after("annotate", src, f"{work};k esc;{answer}"), then)
        time.sleep(1)
        self.assertEqual(self.files(), ["photo.png"])
        # After "keep editing" the work is there, and saving closes the window without a question.
        self.assertEqual(self.after("annotate", src, f"{work};k esc;k esc;k enter"), "closed")
        self.wait_for("(annotated)")

    def test_work_taken_back_needs_no_question(self):
        src = self.picture()
        self.assertEqual(self.after("annotate", src, f"{self.STROKE};k undo;k esc"), "closed")
        self.assertEqual(self.after("redact", src, f"{self.BOX};k undo;close"), "closed")
        self.assertEqual(self.after("crop", src, "p 112 590;r 112 590;p 465 590;r 465 590;k esc"), "closed")   # 1:1, then Reset

    def test_escape_in_the_middle_of_a_drag_keeps_what_was_dragged(self):
        for tool, drag in (("annotate", "p 150 300;m 250 320;m 350 300"), ("redact", "p 200 250;m 300 300;m 360 340"),
                           ("bleep", "p 200 250;m 260 250;m 320 250"), ("crop", "p 45 110;m 100 150;m 150 200")):
            src = self.sound() if tool == "bleep" else self.picture()
            with self.subTest(tool=tool):
                self.assertEqual(self.after(tool, src, f"{drag};k esc"), "asks")
                self.assertEqual(self.after(tool, src, f"{drag};close"), "asks")
                again = f"{drag};k esc;k esc;r 350 300;m 500 400;m 520 420"
                self.assertEqual(self.after(tool, src, again), "open")
                if tool in ("annotate", "redact"):       # one piece of work: one undo takes it back
                    self.assertEqual(self.after(tool, src, f"{again};k undo;k esc"), "closed")
            src.unlink()

    def test_escape_leaves_the_words_and_not_the_window(self):
        src = self.picture()
        text = "p 475 576;r 475 576;p 200 300;r 200 300;t hello"
        self.assertEqual(self.after("annotate", src, f"{text};k esc"), "open")
        self.assertEqual(self.after("annotate", src, f"{text};k esc;k esc"), "closed")     # the words were given up
        self.assertEqual(self.after("annotate", src, f"{text};close"), "asks")             # these were not

    def test_a_save_that_cannot_start_keeps_the_window_and_the_work(self):
        src = self.picture()
        real = self.bin / "nizho-convert"
        real.unlink()
        real.write_text(f"#!/bin/sh\n[ \"$1\" != --details ] || rm \"$0\"\nexec '{CONVERT}' \"$@\"\n")
        real.chmod(0o755)
        self.env["PATH"] = f"{self.bin}:/usr/bin:/bin"
        env = dict(self.env, NIZHO_EDIT_EVENTS="m 1 1;" * 60 + self.STROKE + ";k enter;close",
                   NIZHO_EDIT_SCREENSHOT=str(self.dir / "config" / "last.png"))
        if shutil.which("nizho-convert", path="/usr/bin:/bin"):
            self.skipTest("this computer has a nizho-convert of its own")
        done = subprocess.run([EDIT, "annotate", str(src)], env=env, capture_output=True, text=True, timeout=120)
        self.assertIn("could not start nizho-convert", done.stderr)
        self.assertTrue((self.dir / "config" / "last.png").exists(), "the window closed and took the drawing with it")

    # ---- the accent
    LOOKS = {"dark": ("23,25,29", (0x23, 0x27, 0x2E)), "light": ("246,247,249", (0xFF, 0xFF, 0xFF))}

    def choose(self, look, accent=None, selection=None):
        config = self.dir / "config" / ".config"
        config.mkdir(exist_ok=True)
        (config / "new").write_text((f"[General]\nAccentColor={accent}\n" if accent else "")
                                    + (f"[Colors:Selection]\nBackgroundNormal={selection}\n" if selection else "")
                                    + f"[Colors:Window]\nBackgroundNormal={self.LOOKS[look][0]}\n")
        os.replace(config / "new", config / "kdeglobals")

    def shot(self):
        from PIL import Image
        with Image.open(self.dir / "config" / "last.png") as im:
            return im.convert("RGB")

    PEN = (22, 566)     # on the chosen tool's button, beside its words

    @staticmethod
    def contrast(one, two):
        def light(c):
            return sum(w * (v / 12.92 if v <= 0.03928 else ((v + 0.055) / 1.055) ** 2.4)
                       for w, v in zip((0.2126, 0.7152, 0.0722), (x / 255 for x in c))) + 0.05
        return max(light(one), light(two)) / min(light(one), light(two))

    def words(self, im, area):
        """How well the words in this area can be read: the best contrast of any point with the face they stand on."""
        points = im.crop(area)
        face = points.getpixel((0, 0))
        return max(self.contrast(p, face) for _, p in points.getcolors(points.width * points.height))

    def test_the_accent_is_followed_and_can_be_read(self):
        listed = [l.split() for l in (ROOT / "nizho-shell/nizho-shell-common/accents.list").read_text().splitlines() if l and l[0] != "#"]
        accents = {name: tuple(int(value[i:i + 2], 16) for i in (1, 3, 5)) for name, value in listed}
        accents |= {"the Dot style's orange": (240, 90, 36), "yellow": (255, 235, 0), "navy": (10, 20, 90), "white": (255, 255, 255),
                    "black": (0, 0, 0), "middle grey": (119, 119, 119)}
        src = self.picture()
        # The hidden details are never found here: what the panel says about them moves the words under it.
        (self.bin / "nizho-convert").unlink()
        (self.bin / "nizho-convert").write_text(f'#!/bin/sh\n[ "$1" = --details ] && exit 1\nexec {shlex.quote(str(CONVERT))} "$@"\n')
        (self.bin / "nizho-convert").chmod(0o755)
        for look in self.LOOKS:
            for name, rgb in accents.items():
                with self.subTest(look=look, accent=name):
                    self.choose(look, ",".join(map(str, rgb)))
                    self.run_window("annotate", src, f"{self.STROKE};m 985 36")    # with the pointer on "Hide details"
                    im = self.shot()
                    pen = im.getpixel(self.PEN)
                    if self.contrast(rgb, self.LOOKS[look][1]) >= 1.2:
                        self.assertEqual(pen, rgb)
                    else:      # hardly told from the panel, such as white on white: a deeper (or lighter) shade then
                        self.assertGreaterEqual(self.contrast(pen, self.LOOKS[look][1]), 2.95)
                    self.assertGreaterEqual(self.words(im, (56, 566, 84, 588)), 4.4)          # "Pen", on the accent
                    self.assertGreaterEqual(self.words(im, (690, 566, 750, 588)), 4.4)        # "Clear all"
                    self.assertGreaterEqual(self.words(im, (964, 26, 1036, 48)), 4.4)         # "Hide details"
                    self.assertGreaterEqual(self.words(im, (798, 348, 936, 366)), 4.4)        # "Format, date and folder"
                    edge = im.getpixel((50, 558))                                             # the button's edge
                    self.assertGreaterEqual(self.contrast(edge, self.LOOKS[look][1]), 2.95)

    def test_an_open_window_follows_the_accent(self):
        src = self.picture()
        self.choose("dark", "77,180,145")
        later = threading.Timer(1.5, self.choose, ["dark", "84,151,217"])
        later.start()
        self.run_window("annotate", src, ";".join(["m 5 5"] * 90))
        later.join()
        self.assertEqual(self.shot().getpixel(self.PEN), (84, 151, 217))

    def test_where_the_accent_comes_from(self):
        src = self.picture()
        for accent, selection, seen in ((None, None, (77, 180, 145)), (None, "84,151,217", (84, 151, 217)),
                                        ("202,125,68", "84,151,217", (202, 125, 68)), ("#CA7D44", None, (202, 125, 68)),
                                        ("banana", "84,151,217", (84, 151, 217)), ("a,b,c", None, (77, 180, 145)),
                                        ("300,0,0", None, (77, 180, 145)), ("1,2", None, (77, 180, 145))):
            with self.subTest(accent=accent, selection=selection):
                self.choose("dark", accent, selection)
                self.run_window("annotate", src, "m 1 1")
                self.assertEqual(self.shot().getpixel(self.PEN), seen)

    def test_annotate_draws_and_saves_with_enter(self):
        from PIL import Image
        src = self.picture()
        # A pen stroke across the middle of the picture, then Enter.
        self.run_window("annotate", src, "p 150 300;m 250 320;m 350 300;m 450 320;r 450 320;k enter")
        out = self.wait_for("(annotated)")[0]
        with Image.open(out) as im:
            px = list(im.convert("RGB").get_flattened_data())
            self.assertTrue(any(p != (255, 255, 255) for p in px), "nothing was drawn")

    def test_black_out_box_is_black_in_the_copy(self):
        from PIL import Image
        src = self.picture()
        self.run_window("redact", src, "p 200 250;m 300 300;m 360 340;r 360 340;k enter")
        out = self.wait_for("(redacted)")[0]
        with Image.open(out) as im:
            colors = set(im.convert("RGB").get_flattened_data())
            self.assertIn((0, 0, 0), colors)
            self.assertIn((255, 255, 255), colors)          # only the box, not the whole picture

    def test_nothing_is_saved_until_there_is_something_to_save(self):
        src = self.picture()
        self.run_window("annotate", src, "k enter")
        time.sleep(3)
        self.assertEqual(sorted(p.name for p in self.dir.iterdir() if p.is_file()), ["photo.png"])

    def test_split_cuts_at_the_middle_by_default(self):
        src = self.sound()
        self.run_window("split", src, "k enter")
        parts = self.wait_for("(part ")
        self.assertEqual(len(parts), 2)

    def test_bleep_part_dragged_on_the_timeline_is_saved(self):
        src = self.sound()
        # Drag across the left part of the timeline, then Enter.
        self.run_window("bleep", src, "p 200 250;m 260 250;m 320 250;r 320 250;k enter")
        self.wait_for("(bleeped)")

    def test_hide_private_text_starts_with_the_suggested_boxes(self):
        """The wheel's "Find private text": the window asks for suggestions at once and adds them as boxes."""
        from PIL import Image
        src = self.picture()
        fake = self.bin / "nizho-convert"
        fake.unlink()
        fake.write_text("#!/bin/sh\n"
                        "if [ \"$1\" = --find-private ]; then echo '[{\"kind\": \"email\", \"box\": [40, 30, 200, 60]}]'; exit 0; fi\n"
                        f"exec '{CONVERT}' \"$@\"\n")
        fake.chmod(0o755)
        self.run_window("redact", src, "k enter", extra=("--find-private",))
        out = self.wait_for("(redacted)")[0]
        with Image.open(out) as im:
            rgb = im.convert("RGB")
            self.assertEqual(rgb.getpixel((100, 50)), (0, 0, 0))          # inside the suggested box
            self.assertEqual(rgb.getpixel((500, 300)), (255, 255, 255))   # elsewhere untouched

    def answer(self, question, script):
        """Put a program in nizho-convert's place that answers one question itself."""
        fake = self.bin / "nizho-convert"
        fake.unlink()
        fake.write_text(f"#!/usr/bin/env python3\nimport os, sys\nif sys.argv[1] == {question!r}:\n"
                        + "".join(f"    {line}\n" for line in script.splitlines())
                        + f"    sys.exit()\nos.execv({str(CONVERT)!r}, [{str(CONVERT)!r}] + sys.argv[1:])\n")
        fake.chmod(0o755)

    def open_quietly(self, tool, path):
        """Open the window for a moment: (exit code, its picture or None, what it printed)."""
        shot = self.dir / "config" / "shot.png"
        shot.unlink(missing_ok=True)
        env = dict(self.env, NIZHO_EDIT_SCREENSHOT=str(shot))
        done = subprocess.run([EDIT, tool, str(path)], env=env, capture_output=True, text=True, timeout=120)
        return done.returncode, shot if shot.exists() else None, done.stderr

    def colours(self, shot):
        from PIL import Image
        with Image.open(shot) as im:
            return set(im.convert("RGB").get_flattened_data())

    def test_the_window_shows_the_points_from_the_box_and_never_the_file(self):
        """The file is blue. The box says it is red, so a window that opened the file itself would show blue."""
        from PIL import Image
        src = self.dir / "photo.png"
        Image.new("RGB", (300, 200), (0, 0, 255)).save(src)
        self.answer("--preview", "sys.stdout.buffer.write(b'nizho-picture 300 200 300 200\\n' + bytes((0, 0, 255, 255)) * 60000)")
        for tool in ("crop", "redact", "annotate", "background"):
            code, shot, said = self.open_quietly(tool, src)
            self.assertEqual((code, said), (0, ""), tool)
            seen = self.colours(shot)
            self.assertNotIn((0, 0, 255), seen, tool)
            self.assertIn((255, 0, 0), seen, tool)

    def test_a_drawing_under_a_pictures_name_is_not_drawn(self):
        """Qt went by the content, so the window itself drew an SVG called "photo.png"."""
        from PIL import Image
        Image.new("RGB", (300, 200), (255, 0, 255)).save(self.dir / "private.png")
        src = self.dir / "photo.png"
        src.write_text('<svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink" width="300" height="200">'
                       '<rect width="300" height="200" fill="#00ffff"/>'
                       f'<image width="150" height="200" xlink:href="file://{self.dir}/private.png"/></svg>')
        for tool in ("crop", "background"):
            code, shot, said = self.open_quietly(tool, src)
            self.assertEqual((code, shot), (1, None), tool)
            self.assertIn("photo.png could not be shown", said)

    def test_what_the_box_says_about_itself_is_checked(self):
        """The program in the box may be the file's by now: a size that lies must not reach memory or the screen."""
        src = self.picture()
        for lie in ("b'nizho-picture 100000 100000 100000 100000\\n'",
                    "b'nizho-picture 999999 999999 999999 999999\\n' + b'x' * 100000",
                    "b'nizho-picture -1 -1 5 5\\n'", "b'nizho-picture 0 5 5 5\\n'",
                    "b'nizho-picture 20 20 10 10\\n' + b'x' * 1600",         # larger than the original it is made from
                    "b'nizho-picture 10 10 10 10\\n' + b'x' * 399",           # one byte short
                    "b'nizho-picture 10 10 10 10\\n' + b'x' * 90000",         # more than it said
                    "b'nizho-picture 10 10 10 10 10\\n'", "b'\\x89PNG\\r\\n\\x1a\\n'", "b''",
                    "b'x' * 3000000",
                    "open(sys.argv[2], 'rb').read()"):                        # the file itself in place of points
            self.answer("--preview", f"sys.stdout.buffer.write({lie})")
            code, shot, said = self.open_quietly("crop", src)
            self.assertEqual((code, shot, said.strip()), (1, None, "nizho-edit: photo.png could not be shown"), lie)

    def test_a_box_that_talks_for_ever_or_not_at_all_does_not_open_a_window(self):
        src = self.picture()
        self.answer("--preview", "sys.stdout.buffer.write(b'nizho-picture 10 10 10 10\\n' + b'x' * 400)\n"
                                 "sys.stdout.flush()\nsys.exit(1)")            # the points came, then it failed
        self.assertEqual(self.open_quietly("crop", src)[:2], (1, None))
        self.answer("--waveform", "sys.exit(1)")
        code, shot, said = self.open_quietly("trim", self.sound())            # a sound without a drawing still opens
        self.assertEqual(code, 0)
        self.assertIsNotNone(shot)

    def test_damaged_and_oversized_files_open_no_window_and_leave_nothing(self):
        import struct
        import zlib

        def chunk(kind, data):
            return struct.pack(">I", len(data)) + kind + data + struct.pack(">I", zlib.crc32(kind + data))
        huge = (b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", struct.pack(">IIBBBBB", 100000, 100000, 8, 2, 0, 0, 0))
                + chunk(b"IDAT", zlib.compress(b"\0" * 1000)) + chunk(b"IEND", b""))
        (self.dir / "huge.png").write_bytes(huge)
        whole = self.dir / "whole.mkv"
        subprocess.run(["ffmpeg", "-loglevel", "error", "-f", "lavfi", "-i", "testsrc=size=320x240:rate=25:duration=2", "-c:v", "mpeg4",
                        str(whole)], check=True)
        (self.dir / "cut.mkv").write_bytes(whole.read_bytes()[:300])
        (self.dir / "empty.png").touch()
        (self.dir / "text.jpg").write_text("not a picture")
        before = sorted(self.dir.iterdir())
        for name in ("huge.png", "cut.mkv", "empty.png", "text.jpg"):
            code, shot, said = self.open_quietly("crop", self.dir / name)
            self.assertEqual((code, shot, said.strip()), (1, None, f"nizho-edit: {name} could not be shown"))
        self.assertEqual(sorted(p for p in self.dir.iterdir()), before)

    def test_a_file_replaced_while_it_is_open_is_not_edited(self):
        """The box covers a word in the picture on screen; the file is another picture by the time it is saved."""
        from PIL import Image
        src = self.picture()
        self.answer("--find-private", f"""from PIL import Image
im = Image.new('RGB', (900, 500), (0, 0, 255))
im.save({str(self.dir / 'other.png')!r})
os.replace({str(self.dir / 'other.png')!r}, sys.argv[2])
print('[{{"kind": "email", "box": [40, 30, 200, 60]}}]')""")
        self.run_window("redact", src, "m 1 1;" * 30 + "k enter", extra=("--find-private",),
                        says=["nizho-convert: Couldn't redact: photo.png: the file has changed since it was opened, "
                              "so nothing was saved; open it again"])
        self.assertEqual([p.name for p in self.dir.iterdir() if p.is_file()], ["photo.png"])
        with Image.open(src) as im:
            self.assertEqual(im.size, (900, 500))

    def test_odd_names_and_links_open_and_save(self):
        from PIL import Image
        for name in ("-rf.png", "it's \"quoted\".png", "two\nlines.png", "%d 100%25 #1?.png", " lead.png", "a,b;c$(id)`id`.png"):
            Image.new("RGB", (300, 200), (255, 255, 255)).save(self.dir / name)
            self.run_window("background", self.dir / name, "k enter")
            self.wait_for(Path(name).stem + " (with background)")
        (self.dir / "link.png").symlink_to(self.dir / " lead.png")
        self.run_window("redact", self.dir / "link.png", "p 300 300;m 360 340;r 360 340;k enter")
        self.wait_for(" lead (redacted)")                                     # beside the file the link leads to
        self.assertTrue((self.dir / "link.png").is_symlink())

    def test_nothing_opens_without_the_sandbox(self):
        """No bubblewrap: the window must not fall back to opening the file itself."""
        src = self.picture()
        (self.bin / "nizho-convert").unlink()
        (self.bin / "nizho-convert").write_text(f"#!/bin/sh\nPATH=/nonexistent exec {sys.executable} '{CONVERT}' \"$@\"\n")
        (self.bin / "nizho-convert").chmod(0o755)
        self.assertEqual(self.open_quietly("crop", src)[:2], (1, None))

    def test_zoom_in_makes_the_same_drag_cover_less(self):
        """After one zoom in (x1.5), a drag across the same screen area covers 1/1.5 as much in each direction."""
        from PIL import Image
        src = self.picture()
        drag = "p 330 280;m 360 300;m 410 340;r 410 340"
        self.run_window("redact", src, drag + ";k enter")
        plain = self.wait_for("(redacted)")[0]
        zoomed_src = self.dir / "zoomed.png"
        shutil.copy(src, zoomed_src)
        # The "+" button sits on the title's line, at the right of the picture's area.
        self.run_window("redact", zoomed_src, "p 742 38;r 742 38;" + drag + ";k enter")
        zoomed = self.wait_for("zoomed (redacted)")[0]

        def black(path):
            with Image.open(path) as im:
                return sum(1 for px in im.convert("L").get_flattened_data() if px < 20)
        ratio = black(plain) / max(1, black(zoomed))
        self.assertTrue(1.8 < ratio < 2.8, f"area ratio {ratio:.2f}, expected about 2.25")

    def test_crop_to_a_square(self):
        from PIL import Image
        src = self.picture()
        # The "1:1" shape button sits second in the row of shapes, then Enter.
        done = self.run_window("crop", src, "p 112 590;r 112 590;k enter")
        self.assertNotIn("multimedia", done.stderr)                  # pictures never start the player
        out = self.wait_for("(cropped)")[0]
        with Image.open(out) as im:
            self.assertEqual(im.size, (500, 500))

    def test_crop_by_dragging_a_side(self):
        from PIL import Image
        src = self.picture()
        # Free shape: the right side's handle, dragged left by half the picture's width on screen.
        self.run_window("crop", src, "m 1 1")                       # a first look, to find the box on screen
        geo = self.crop_geometry()
        x, y = geo["right"], geo["middle"]
        self.run_window("crop", src, f"p {x} {y};m {x - 60} {y};m {x - geo['half']} {y};r {x - geo['half']} {y};k enter")
        out = self.wait_for("(cropped)")[0]
        with Image.open(out) as im:
            self.assertEqual(im.size[1], 500)                         # as tall as before
            self.assertTrue(350 <= im.size[0] <= 450, im.size)          # about half as wide

    def test_background_adds_room_around_the_picture(self):
        from PIL import Image
        src = self.picture()
        self.run_window("background", src, "k enter")
        out = self.wait_for("(with background)")[0]
        with Image.open(out) as im:
            self.assertEqual(im.size, (800 + 120, 500 + 120))           # 60 px on every side by default

    def test_trim_saves_the_part_kept(self):
        src = self.sound()
        self.run_window("trim", src, "k enter")
        self.wait_for("(trimmed)")

    def test_play_shows_the_video_in_the_window(self):
        from PIL import Image
        src = self.dir / "clip.mp4"
        subprocess.run(["ffmpeg", "-loglevel", "error", "-f", "lavfi", "-i",
                        "color=red:size=320x240:rate=25:duration=1.5[a];color=blue:size=320x240:rate=25:duration=9[b];[a][b]concat=n=2",
                        "-c:v", "mpeg4", "-q:v", "3", str(src)], check=True)

        def middle():
            with Image.open(self.dir / "config" / "last.png") as im:
                return im.convert("RGB").getpixel((390, 190))
        self.run_window("trim", src, "m 1 1")
        self.assertGreater(middle()[0], 200)                                  # the frame a second in: red
        self.run_window("trim", src, "p 100 301;r 100 301" + ";m 1 1" * 100)  # Play, then four seconds
        self.assertGreater(middle()[2], 200)                                  # blue: it plays
        self.assertLess(middle()[0], 60)

    def test_a_missing_file_is_refused_plainly(self):
        done = subprocess.run([EDIT, "crop", str(self.dir / "nothing.png")], env=self.env, capture_output=True,
                              text=True, timeout=30)
        self.assertEqual(done.returncode, 2)
        self.assertIn("usage", done.stderr)


class SourceTest(unittest.TestCase):
    def test_nothing_in_the_window_can_open_a_picture_or_a_video(self):
        source = "".join((ROOT / "convert" / "edit" / f).read_text() for f in ("main.cpp", "Boxed.h", "Player.h", "Player.cpp", "Edit.qml"))
        for opener in ("QImageReader", "QPixmap(m_file", "QImage(m_file", "loadFromData", "fromData", "QMovie", "QSvg", "AnimatedImage",
                       "MediaPlayer", "QAudioDecoder", "SoundEffect"):
            self.assertNotIn(opener, source)
        self.assertNotRegex(source, r"source:[^\n]*file(Url|Path)")


PLAYER_TEST = os.environ.get("NIZHO_EDIT_PLAYER_TEST", "")


@unittest.skipUnless(PLAYER_TEST and shutil.which("ffmpeg"), "set NIZHO_EDIT_PLAYER_TEST to a built tst_player")
class PlayerTest(unittest.TestCase):
    """convert/edit/tests/tst_player.cpp with real files: a part plays and stops at its end, shows the right picture,
    leaves nothing running, and believes nothing that comes out of the box."""

    def test_player(self):
        with tempfile.TemporaryDirectory() as tmp:
            tmp = Path(tmp)
            for name in ("bin", "tmp", "clips"):
                (tmp / name).mkdir()
            (tmp / "bin" / "nizho-convert").symlink_to(CONVERT)
            clips = tmp / "clips"

            def make(name, *args):
                subprocess.run(["ffmpeg", "-loglevel", "error", *args, str(clips / name)], check=True)
            tone = ("-f", "lavfi", "-i", "sine=frequency=300:duration=6")
            colours = ("-f", "lavfi", "-i", "color=red:size=320x240:rate=25:duration=3[a];color=blue:size=320x240:rate=25:duration=3[b];"
                       "[a][b]concat=n=2")
            make("talk.wav", *tone)
            # mpeg4 and aac are encoders that Fedora's ffmpeg-free has too.
            make("clip.mp4", *colours, *tone, "-c:v", "mpeg4", "-q:v", "3", "-c:a", "aac", "-shortest")
            make("silent.mp4", *colours, "-t", "2", "-c:v", "mpeg4")
            (clips / "broken.mp4").write_bytes((clips / "clip.mp4").read_bytes()[:2000])
            env = dict(os.environ, QT_QPA_PLATFORM="offscreen", QT_FORCE_STDERR_LOGGING="1", XDG_RUNTIME_DIR=str(tmp),
                       DBUS_SESSION_BUS_ADDRESS=f"unix:path={tmp}/no-bus",
                       PATH=f"{tmp / 'bin'}:{os.environ['PATH']}", TMPDIR=str(tmp / "tmp"), CLIPS=str(clips),
                       PULSE_SERVER="unix:/nonexistent", PIPEWIRE_REMOTE="/nonexistent")
            done = subprocess.run([PLAYER_TEST], env=env, capture_output=True, text=True, timeout=240)
            self.assertEqual(done.returncode, 0, done.stdout + done.stderr)


if __name__ == "__main__":
    unittest.main()
