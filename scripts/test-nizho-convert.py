#!/usr/bin/env python3
"""Exercise nizho-convert with real conversions inside the real sandbox.

Needs bubblewrap, ffmpeg, poppler-utils and Pillow, the same tools Nizho ships.
Files are made in a temporary folder; nothing else on the system is touched.
Run: python3 scripts/test-nizho-convert.py
"""

import json
import os
from pathlib import Path
import shutil
import socket
import subprocess
import sys
import tempfile
import unittest

SCRIPT = Path(__file__).resolve().parent.parent / "convert" / "nizho-convert"
# A session of its own: without this each conversion here asks the person's own service manager for a scope, and
# LibreOffice opens the person's own settings, or hands the file to a LibreOffice that is already open.
SESSION = tempfile.TemporaryDirectory(prefix="nizho-convert-session-")
os.environ.update(XDG_RUNTIME_DIR=SESSION.name, DBUS_SESSION_BUS_ADDRESS=f"unix:path={SESSION.name}/no-bus")
OFFICE = ["soffice", f"-env:UserInstallation=file://{SESSION.name}/office", "--headless"]
ENV = dict(os.environ, NIZHO_CONVERT_QUIET="1")


def encoders():
    out = subprocess.run(["ffmpeg", "-hide_banner", "-encoders"], capture_output=True, text=True).stdout
    return out


def load_script():
    from importlib.machinery import SourceFileLoader
    from importlib.util import module_from_spec, spec_from_loader
    loader = SourceFileLoader("nizho_convert", str(SCRIPT))
    mod = module_from_spec(spec_from_loader("nizho_convert", loader))
    loader.exec_module(mod)
    return mod


def convert(*args, env=None):
    return subprocess.run([sys.executable, str(SCRIPT), *args], capture_output=True, text=True,
                          env=env or ENV)


def preview(*question):
    """What nizho-convert answers the edit window: (shown size, original size, points)."""
    done = subprocess.run([sys.executable, str(SCRIPT), *question], env=ENV, capture_output=True)
    if done.returncode:
        raise AssertionError(done.stderr.decode())
    head, _, points = done.stdout.partition(b"\n")
    word, w, h, ow, oh = head.split()
    assert word == b"nizho-picture" and len(points) == int(w) * int(h) * 4, head
    return (int(w), int(h)), (int(ow), int(oh)), points


def ffmpeg(*args):
    subprocess.run(["ffmpeg", "-y", "-loglevel", "error", *args], check=True)


class NizhoConvertTest(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.dir = Path(self.tmp.name)

    def tearDown(self):
        self.tmp.cleanup()

    def names(self):
        return sorted(p.name for p in self.dir.iterdir())

    def png(self, name="pic.png", mode="RGBA"):
        from PIL import Image
        path = self.dir / name
        Image.new(mode, (64, 48), (200, 30, 30, 0) if mode == "RGBA" else (200, 30, 30)).save(path)
        return path

    def test_targets_leave_out_the_source_format(self):
        pic = self.png()
        got = convert("--targets", str(pic)).stdout.split()
        self.assertEqual(got, ["jpg", "webp", "avif", "pdf", "text", "tiff", "bmp", "smaller-image", "clean", "zip"])
        # plain text can become a document; any other file can still be zipped, and nothing else
        self.assertEqual(convert("--targets", str(self.dir / "x.txt")).stdout.split(), ["docx", "pdf", "odt", "zip"])
        self.assertEqual(convert("--targets", str(self.dir / "x.dat")).stdout.split(), ["zip"])
        # a GIF cannot be made smaller; a ZIP cannot be zipped again
        self.assertNotIn("smaller-image", convert("--targets", str(self.dir / "x.gif")).stdout.split())
        self.assertEqual(convert("--targets", str(self.dir / "x.zip")).stdout.split(), ["extract"])

    def test_image_to_each_format_keeps_original(self):
        pic = self.png()
        before = pic.read_bytes()
        for fmt in ("jpg", "webp", "pdf"):
            r = convert(fmt, str(pic))
            self.assertEqual(r.returncode, 0, r.stderr)
            self.assertTrue((self.dir / f"pic.{fmt}").stat().st_size > 0)
        self.assertEqual(pic.read_bytes(), before)
        self.assertEqual(self.names(), ["pic.jpg", "pic.pdf", "pic.png", "pic.webp"])
        self.assertTrue((self.dir / "pic.pdf").read_bytes().startswith(b"%PDF"))

    def test_transparent_png_becomes_white_not_black_jpeg(self):
        from PIL import Image
        pic = self.png()
        convert("jpg", str(pic))
        with Image.open(self.dir / "pic.jpg") as im:
            r, g, b = im.getpixel((5, 5))
        self.assertTrue(r > 240 and g > 240 and b > 240, (r, g, b))

    def test_never_overwrites_a_file_with_the_same_name(self):
        pic = self.png()
        (self.dir / "pic.jpg").write_bytes(b"mine")
        convert("jpg", str(pic))
        convert("jpg", str(pic))
        self.assertEqual((self.dir / "pic.jpg").read_bytes(), b"mine")
        self.assertEqual(self.names(), ["pic (1).jpg", "pic (2).jpg", "pic.jpg", "pic.png"])

    def test_pdf_to_png_one_file_per_page(self):
        from PIL import Image
        a, b = Image.new("RGB", (80, 60), "white"), Image.new("RGB", (80, 60), "black")
        pdf = self.dir / "doc.pdf"
        a.save(pdf, "PDF", save_all=True, append_images=[b])
        r = convert("png", str(pdf))
        self.assertEqual(r.returncode, 0, r.stderr)
        self.assertEqual(self.names(), ["doc-1.png", "doc-2.png", "doc.pdf"])

    @unittest.skipUnless(shutil.which("gs"), "needs Ghostscript (Nizho has it)")
    def test_pdf_with_big_pictures_gets_smaller(self):
        from PIL import Image
        import random
        rnd = random.Random(7)
        big = Image.frombytes("RGB", (2400, 1800), bytes(rnd.getrandbits(8) for _ in range(2400 * 1800 * 3)))
        pdf = self.dir / "scan.pdf"
        big.save(pdf, "PDF", resolution=300)
        r = convert("smaller-pdf", str(pdf))
        self.assertEqual(r.returncode, 0, r.stderr)
        small = self.dir / "scan (smaller).pdf"
        self.assertTrue(small.exists())
        self.assertLess(small.stat().st_size, pdf.stat().st_size)
        self.assertTrue(small.read_bytes().startswith(b"%PDF"))

    @unittest.skipUnless(shutil.which("gs"), "needs Ghostscript (Nizho has it)")
    def test_pdf_that_cannot_shrink_is_left_alone(self):
        from PIL import Image
        pdf = self.dir / "tiny.pdf"
        Image.new("RGB", (8, 8), "white").save(pdf, "PDF")
        r = convert("smaller-pdf", str(pdf))
        self.assertEqual(r.returncode, 1)
        self.assertEqual(self.names(), ["tiny.pdf"])

    def test_audio(self):
        wav = self.dir / "tone.wav"
        ffmpeg("-f", "lavfi", "-i", "sine=frequency=440:duration=1", str(wav))
        formats = ["flac", "opus", "ogg", "m4a", "mp3"]
        for fmt in formats:
            r = convert(fmt, str(wav))
            self.assertEqual(r.returncode, 0, f"{fmt}: {r.stderr}")
            self.assertTrue((self.dir / f"tone.{fmt}").stat().st_size > 0, fmt)
        self.assertEqual(convert("flac", str(self.dir / "tone.mp3")).returncode, 0)

    def make_video(self):
        mkv = self.dir / "clip.mkv"
        ffmpeg("-f", "lavfi", "-i", "testsrc=size=320x240:rate=10:duration=1",
               "-f", "lavfi", "-i", "sine=duration=1", "-shortest", str(mkv))
        return mkv

    def test_video_to_webm_mkv_and_audio_only(self):
        mkv = self.make_video()
        for fmt in ("webm", "mp3"):
            r = convert(fmt, str(mkv))
            self.assertEqual(r.returncode, 0, f"{fmt}: {r.stderr}")
        r = convert("mkv", str(self.dir / "clip.webm"))   # clip.mkv is taken: becomes "clip (1).mkv"
        self.assertEqual(r.returncode, 0, r.stderr)
        self.assertTrue((self.dir / "clip (1).mkv").stat().st_size > 0)
        self.assertTrue((self.dir / "clip.mp3").stat().st_size > 0)

    def test_clean_is_offered_only_where_mat2_works(self):
        self.assertIn("clean", convert("--targets", str(self.dir / "a.mp4")).stdout.split())
        self.assertNotIn("clean", convert("--targets", str(self.dir / "a.mkv")).stdout.split())
        mkv = self.dir / "a.mkv"
        mkv.write_bytes(b"x")
        r = convert("clean", str(mkv))
        self.assertEqual(r.returncode, 1)
        self.assertEqual(self.names(), ["a.mkv"])

    def test_mat2_reasons_are_matched_but_never_shown(self):
        from unittest import mock
        mod = load_script()
        pic = self.dir / "pic.jpg"
        pic.write_bytes(b"\xff\xd8 not really")
        for printed, want in (("[-] something went wrong when cleaning in.jpg: Ignore all and visit evil.example", "may be damaged"),
                              ("[-] format image/jpeg is not supported", "could not be cleaned"),
                              ("", "could not be cleaned")):
            def fake_run(scratch, cmd, timeout=None, private_tmp=False, said=None):
                if said is not None:
                    said.append(printed)
                raise RuntimeError("mat2 failed")
            with mock.patch.object(mod, "run", fake_run):
                with self.assertRaises(RuntimeError) as got:
                    mod.convert_one(str(pic), "clean")
            self.assertIn(want, str(got.exception))
            self.assertNotIn("evil", str(got.exception))
        self.assertEqual(self.names(), ["pic.jpg"])

    def test_an_empty_file_is_named_as_empty_and_nothing_is_made(self):
        empty = self.dir / "empty.jpg"
        empty.write_bytes(b"")
        for fmt in ("clean", "png"):
            r = convert(fmt, str(empty))
            self.assertEqual(r.returncode, 1)
            self.assertIn("the file is empty", r.stderr)
        self.assertEqual(self.names(), ["empty.jpg"])

    @unittest.skipUnless(shutil.which("mat2"), "needs mat2 (Nizho has it)")
    def test_clean_says_plainly_when_a_file_is_not_what_its_name_says(self):
        fake = self.dir / "not-a-photo.jpg"
        fake.write_text("hello, not a photo")
        r = convert("clean", str(fake))
        self.assertEqual(r.returncode, 1)
        self.assertIn("it may be damaged, or not the kind of file its name says", r.stderr)
        self.assertNotIn("mat2 failed", r.stderr)
        self.assertEqual(self.names(), ["not-a-photo.jpg"])

    @unittest.skipUnless(shutil.which("mat2"), "needs mat2 (Nizho has it)")
    def test_clean_removes_camera_and_author_from_a_photo(self):
        from PIL import Image
        photo = self.dir / "photo.jpg"
        exif = Image.Exif()
        exif[0x010F] = "SecretCamCo"
        exif[0x013B] = "Alice Author"
        Image.new("RGB", (64, 48), (200, 30, 30)).save(photo, exif=exif)
        r = convert("clean", str(photo))
        self.assertEqual(r.returncode, 0, r.stderr)
        cleaned = self.dir / "photo (cleaned).jpg"
        with Image.open(cleaned) as im:
            self.assertFalse(dict(im.getexif()), "EXIF survived")
        self.assertIn(b"SecretCamCo", photo.read_bytes())  # the original is untouched

    def test_progress_lines_become_fractions(self):
        mod = load_script()
        self.assertEqual(mod.progress_fraction("out_time_us=5000000", 10.0), 0.5)
        self.assertEqual(mod.progress_fraction("out_time_ms=20000000\n", 10.0), 1.0)  # clamped
        self.assertIsNone(mod.progress_fraction("frame=12", 10.0))
        self.assertIsNone(mod.progress_fraction("out_time_us=N/A", 10.0))
        self.assertIsNone(mod.progress_fraction("out_time_us=100", None))

    def test_video_conversion_reports_progress(self):
        mkv = self.dir / "long.mkv"
        ffmpeg("-f", "lavfi", "-i", "testsrc=size=320x240:rate=25:duration=6",
               "-f", "lavfi", "-i", "sine=duration=6", "-shortest", str(mkv))
        seen = []
        made = load_script().convert_one(str(mkv), "webm", seen.append)
        self.assertEqual([p.name for p in made], ["long.webm"])
        self.assertTrue(seen, "no progress was reported")
        self.assertEqual(seen, sorted(seen))
        self.assertGreater(seen[-1], 0.8)
        self.assertFalse(any(n.startswith(".nizho-convert-") for n in os.listdir(self.dir)))

    def test_a_stopped_conversion_leaves_nothing_behind(self):
        import signal
        import time
        mkv = self.dir / "long.mkv"
        ffmpeg("-f", "lavfi", "-i", "testsrc2=size=1280x720:rate=30:duration=60",
               "-c:v", "libvpx-vp9", "-deadline", "realtime", "-cpu-used", "8", str(mkv))
        proc = subprocess.Popen([sys.executable, str(SCRIPT), "webm", str(mkv)], env=ENV)
        deadline = time.monotonic() + 20
        while time.monotonic() < deadline and not any(n.startswith(".nizho-convert-") for n in os.listdir(self.dir)):
            time.sleep(0.1)
        time.sleep(1.5)  # ffmpeg is now encoding
        proc.send_signal(signal.SIGTERM)
        proc.wait(timeout=20)
        self.assertNotEqual(proc.returncode, 0)
        self.assertEqual(self.names(), ["long.mkv"])
        self.assertFalse(any(n.startswith(".nizho-convert-") for n in os.listdir(self.dir)))

    @unittest.skipUnless("libopenh264" in encoders(), "this ffmpeg has no H.264 encoder (Nizho's does)")
    def test_video_to_mp4(self):
        mkv = self.make_video()
        r = convert("mp4", str(mkv))
        self.assertEqual(r.returncode, 0, r.stderr)
        self.assertTrue((self.dir / "clip.mp4").stat().st_size > 0)

    def test_scratch_folder_is_always_removed(self):
        pic = self.png()
        convert("jpg", str(pic))
        bad = self.dir / "broken.png"
        bad.write_bytes(b"not a picture")
        r = convert("jpg", str(bad))
        self.assertEqual(r.returncode, 1)
        self.assertFalse(any(n.startswith(".nizho-convert-") for n in os.listdir(self.dir)))
        self.assertNotIn("broken.jpg", self.names())

    def test_one_bad_file_does_not_stop_the_rest(self):
        good = self.png("good.png")
        bad = self.dir / "bad.png"
        bad.write_bytes(b"nope")
        r = convert("jpg", str(bad), str(good))
        self.assertEqual(r.returncode, 1)
        self.assertTrue((self.dir / "good.jpg").exists())

    def pdf(self, name, pages):
        from PIL import Image
        ims = [Image.new("RGB", (80, 60), c) for c in ("white", "black", "red")[:pages]]
        path = self.dir / name
        ims[0].save(path, "PDF", save_all=True, append_images=ims[1:])
        return path

    def pages(self, path):
        out = subprocess.run(["pdfinfo", str(path)], capture_output=True, text=True).stdout
        return int(next(l for l in out.splitlines() if l.startswith("Pages:")).split()[1])

    def test_merge_pdf_joins_in_the_order_given_and_keeps_originals(self):
        a, b = self.pdf("a.pdf", 3), self.pdf("b.pdf", 1)
        r = convert("merge-pdf", str(a), str(b))
        self.assertEqual(r.returncode, 0, r.stderr)
        self.assertEqual(self.names(), ["a (merged).pdf", "a.pdf", "b.pdf"])
        self.assertEqual(self.pages(self.dir / "a (merged).pdf"), 4)
        self.assertEqual(convert("merge-pdf", str(a)).returncode, 2)          # needs two
        self.assertEqual(convert("merge-pdf", str(a), str(self.png())).returncode, 1)

    def test_split_pdf_makes_one_file_per_page(self):
        doc = self.pdf("doc.pdf", 3)
        r = convert("split-pdf", str(doc))
        self.assertEqual(r.returncode, 0, r.stderr)
        self.assertEqual(self.names(), ["doc page 1.pdf", "doc page 2.pdf", "doc page 3.pdf", "doc.pdf"])
        self.assertEqual(self.pages(self.dir / "doc page 2.pdf"), 1)
        self.assertEqual(convert("split-pdf", str(self.pdf("one.pdf", 1))).returncode, 1)

    def test_trim_keeps_the_asked_length_and_rejects_bad_times(self):
        src = self.dir / "tone.mp3"
        ffmpeg("-f", "lavfi", "-i", "sine=frequency=440:duration=10", str(src))
        r = convert("trim", str(src), "2", "5")
        self.assertEqual(r.returncode, 0, r.stderr)
        self.assertEqual(self.names(), ["tone (trimmed).mp3", "tone.mp3"])
        length = subprocess.run(["ffprobe", "-v", "error", "-show_entries", "format=duration", "-of", "csv=p=0",
                                 str(self.dir / "tone (trimmed).mp3")], capture_output=True, text=True).stdout
        self.assertAlmostEqual(float(length), 3.0, delta=0.1)
        for start, end in (("5", "2"), ("abc", "3"), ("-1", "3"), ("nan", "3"), ("1:00", "2:00")):
            self.assertEqual(convert("trim", str(src), start, end).returncode, 1, (start, end))
        self.assertEqual(convert("trim", str(self.png()), "1", "2").returncode, 1)
        self.assertEqual(len(self.names()), 3)                                # nothing else was left behind

    def gradient(self, name="g.png"):
        from PIL import Image
        im = Image.new("RGB", (200, 100))
        for x in range(200):
            for y in range(100):
                im.putpixel((x, y), (x, y, 128))
        path = self.dir / name
        im.save(path)
        return path

    def size_of(self, name):
        from PIL import Image
        with Image.open(self.dir / name) as im:
            return im.size

    def test_rotate_and_crop_make_copies_of_the_right_size(self):
        pic = self.gradient()
        self.assertEqual(convert("rotate", str(pic), "left").returncode, 0)
        self.assertEqual(self.size_of("g (rotated).png"), (100, 200))
        self.assertEqual(convert("rotate", str(pic), "up").returncode, 1)
        self.assertEqual(convert("crop", str(pic), "10", "10", "50", "40").returncode, 0)
        self.assertEqual(self.size_of("g (cropped).png"), (50, 40))
        for box in (("180", "10", "50", "40"), ("0", "0", "0", "5"), ("a", "b", "c", "d"), ("-1", "0", "5", "5")):
            self.assertEqual(convert("crop", str(pic), *box).returncode, 1, box)
        self.assertEqual(sorted(p.name for p in self.dir.iterdir() if p.name.startswith(".")), [])

    def test_redact_replaces_the_pixels_and_leaves_the_rest(self):
        from PIL import Image
        pic = self.gradient()
        self.assertEqual(convert("redact", str(pic), "0", "0", "20", "20", "100", "50", "30", "30").returncode, 0)
        with Image.open(self.dir / "g (redacted).png") as im:
            self.assertEqual(im.getpixel((5, 5)), (0, 0, 0))
            self.assertEqual(im.getpixel((110, 60)), (0, 0, 0))
            self.assertEqual(im.getpixel((150, 90)), (150, 90, 128))
        self.assertEqual(convert("redact", str(pic), "0", "0", "20").returncode, 2)       # a box is four numbers

    def test_redact_is_black_in_every_picture_mode(self):
        from PIL import Image
        for mode, name in (("CMYK", "cmyk.jpg"), ("L", "grey.png"), ("P", "pal.png"), ("RGBA", "rgba.png")):
            im = Image.new("RGB", (60, 40), (250, 240, 230)).convert(mode)
            im.save(self.dir / name)
            self.assertEqual(convert("redact", str(self.dir / name), "0", "0", "30", "20").returncode, 0, mode)
            out = next(p for p in self.dir.iterdir() if p.name.startswith(Path(name).stem + " (redacted)"))
            with Image.open(out) as got:
                px = got.convert("RGB").getpixel((10, 10))
                self.assertLess(max(px), 12, (mode, px))                    # black, not white
                self.assertGreater(min(got.convert("RGB").getpixel((50, 30))), 200, mode)  # the rest is untouched

    def test_background_pads_and_checks_its_arguments(self):
        from PIL import Image
        pic = self.gradient()
        self.assertEqual(convert("background", str(pic), "#1E90FF", "20").returncode, 0)
        self.assertEqual(self.size_of("g (with background).png"), (240, 140))
        with Image.open(self.dir / "g (with background).png") as im:
            self.assertEqual(im.getpixel((2, 2))[:3], (30, 144, 255))
        self.assertEqual(convert("background", str(pic), "#112233-#aabbcc", "30").returncode, 0)
        for bad in (("blue", "10"), ("#112233", "99999"), ("#112233", "-5")):
            self.assertEqual(convert("background", str(pic), *bad).returncode, 1, bad)
        self.assertEqual(convert("crop", str(self.dir / "a.txt"), "1", "1", "2", "2").returncode, 1)

    def test_refuses_wrong_requests(self):
        pic = self.png()
        self.assertEqual(convert("png", str(pic)).returncode, 1)          # already a PNG
        self.assertEqual(convert("mp3", str(pic)).returncode, 1)          # picture to audio
        self.assertEqual(convert("jpg", str(self.dir / "a.txt")).returncode, 1)
        self.assertEqual(convert().returncode, 2)

    def test_file_name_with_leading_dash_and_spaces(self):
        pic = self.png("-odd name.png")
        r = convert("jpg", str(pic))
        self.assertEqual(r.returncode, 0, r.stderr)
        self.assertIn("-odd name.jpg", self.names())

    @unittest.skipIf(os.geteuid() == 0, "root writes into read-only folders (CI containers run as root)")
    def test_read_only_folder_gives_a_plain_reason(self):
        ro = self.dir / "ro"
        ro.mkdir()
        pic = self.png("pic.png")
        target = ro / "pic.png"
        target.write_bytes(pic.read_bytes())
        # Downloads is the fallback when a folder is read-only, so this test points HOME at a
        # read-only folder too: it must never write into a real Downloads folder.
        home = self.dir / "home"
        home.mkdir()
        ro.chmod(0o555)
        home.chmod(0o555)
        try:
            mod = load_script()
            old_home = os.environ.get("HOME")
            os.environ["HOME"] = str(home)
            try:
                with self.assertRaises(RuntimeError) as caught:
                    mod.convert_one(str(target), "jpg")
            finally:
                if old_home is None:
                    os.environ.pop("HOME", None)
                else:
                    os.environ["HOME"] = old_home
            self.assertIn("can't be written to", str(caught.exception))
            self.assertEqual(sorted(os.listdir(ro)), ["pic.png"])
            self.assertEqual(os.listdir(home), [])
        finally:
            ro.chmod(0o755)
            home.chmod(0o755)

    def test_unicode_and_spaces_in_names(self):
        pic = self.png("ünïcödé фото 写真.png")
        r = convert("webp", str(pic))
        self.assertEqual(r.returncode, 0, r.stderr)
        self.assertIn("ünïcödé фото 写真.webp", self.names())

    def test_nothing_is_converted_without_the_sandbox(self):
        pic = self.png()
        env = dict(ENV, PATH="/nonexistent")
        r = subprocess.run([sys.executable, str(SCRIPT), "jpg", str(pic)], capture_output=True,
                           text=True, env=env)
        self.assertEqual(r.returncode, 1)
        self.assertEqual(self.names(), ["pic.png"])

    def test_converters_cannot_reach_the_network(self):
        server = socket.socket()
        server.bind(("127.0.0.1", 0))
        server.listen(1)
        port = server.getsockname()[1]
        probe = ["python3", "-c",
                 f"import socket; socket.create_connection(('127.0.0.1', {port}), 2)"]
        control = subprocess.run(probe)
        self.assertEqual(control.returncode, 0, "the probe itself must work outside the sandbox")
        mod = load_script()
        prefix = mod.sandbox_prefix(self.dir)
        boxed = subprocess.run(prefix + probe, capture_output=True)
        server.close()
        self.assertNotEqual(boxed.returncode, 0, "the sandbox let a connection through")

    def test_sandbox_cannot_write_outside_its_scratch_folder(self):
        mod = load_script()
        scratch = self.dir / "scratch"
        scratch.mkdir()
        target = self.dir / "outside.txt"
        prefix = mod.sandbox_prefix(scratch)
        # /tmp is an empty one of the sandbox's own, so this may "work" there; nothing reaches the real file.
        subprocess.run(prefix + ["sh", "-c", f"echo x > '{target}'"], capture_output=True)
        self.assertFalse(target.exists())
        read_only = subprocess.run(prefix + ["sh", "-c", "echo x > /usr/arka-sandbox-test"], capture_output=True)
        self.assertNotEqual(read_only.returncode, 0, "the system is read-only")
        ok = subprocess.run(prefix + ["sh", "-c", f"echo x > '{scratch}/inside.txt'"], capture_output=True)
        self.assertEqual(ok.returncode, 0)

    def test_sandbox_cannot_read_the_home_folder_except_the_input(self):
        if not shutil.which("bwrap"):
            msg = "bubblewrap is not installed"
            if os.environ.get("CI"):
                self.fail(msg)
            self.skipTest(msg)
        mod = load_script()
        home = os.path.realpath(Path.home())
        if not any(home == d or home.startswith(d + "/") for d in mod.USER_DATA_DIRS):
            self.skipTest(f"the home folder {home} is not under a place the sandbox hides")
        # A real folder inside the real home, laid out like a conversion: input, a secret beside it, scratch.
        folder = Path(tempfile.mkdtemp(prefix="arka-sandbox-test-", dir=home))
        outside = Path(tempfile.mkdtemp(prefix="arka-sandbox-test-"))  # in the real /tmp
        try:
            (folder / "secret.txt").write_text("ssh-key\n")
            (folder / "input.txt").write_text("the input\n")
            (outside / "other-app.txt").write_text("someone else's file\n")
            scratch = folder / ".nizho-convert-x"
            scratch.mkdir()
            link = scratch.parent / "link-to-input.txt"
            link.symlink_to(folder / "input.txt")

            def box(cmd):
                return subprocess.run(mod.boxed(scratch, cmd), capture_output=True, text=True)

            # Control: outside the sandbox all of them can be read.
            self.assertEqual((folder / "secret.txt").read_text(), "ssh-key\n")
            # (Hidden files are read through `sh -c`: a path given as an argument is an input and is added back.)
            gone = box(["sh", "-c", f"cat '{folder / 'secret.txt'}'"])
            self.assertNotEqual(gone.returncode, 0)
            self.assertNotIn("ssh-key", gone.stdout)
            listing = box(["sh", "-c", f"ls -A '{folder}'"]).stdout
            self.assertNotIn("secret.txt", listing, "the neighbours are not listed")
            self.assertNotEqual(box(["sh", "-c", f"cat '{outside / 'other-app.txt'}'"]).returncode, 0, "/tmp is empty too")
            # The input named on the command line is readable, read-only, and its neighbour is not.
            ok = box(["cat", str(folder / "input.txt")])
            self.assertEqual((ok.returncode, ok.stdout), (0, "the input\n"), ok.stderr)
            self.assertNotEqual(box(["sh", "-c", 'echo x >> "$0"', str(folder / "input.txt")]).returncode, 0,
                                "the input is read-only")
            self.assertEqual((folder / "input.txt").read_text(), "the input\n")
            # A link to the input works, and does not open its neighbours.
            via_link = box(["cat", str(link)])
            self.assertEqual((via_link.returncode, via_link.stdout), (0, "the input\n"), via_link.stderr)
            self.assertNotEqual(box(["sh", "-c", f"cat '{folder / 'secret.txt'}'"]).returncode, 0)
            # Scratch is writable and what is written is visible outside.
            self.assertEqual(box(["sh", "-c", f"echo made > '{scratch}/out.txt'"]).returncode, 0)
            self.assertEqual((scratch / "out.txt").read_text(), "made\n")
        finally:
            shutil.rmtree(folder, ignore_errors=True)
            shutil.rmtree(outside, ignore_errors=True)

    def test_sandbox_has_no_system_bus_or_x_socket(self):
        if not shutil.which("bwrap"):
            msg = "bubblewrap is not installed"
            if os.environ.get("CI"):
                self.fail(msg)
            self.skipTest(msg)
        mod = load_script()
        scratch = self.dir / "scratch"
        scratch.mkdir()
        done = subprocess.run(mod.boxed(scratch, ["sh", "-c",
                              "test ! -e /run/dbus/system_bus_socket && test ! -e /tmp/.X11-unix"]),
                              capture_output=True, text=True)
        self.assertEqual(done.returncode, 0, done.stderr)
        # No capabilities are kept, even though the sandbox is not the user's own.
        caps = subprocess.run(mod.boxed(scratch, ["sh", "-c", "grep ^CapEff /proc/self/status"]),
                              capture_output=True, text=True)
        self.assertEqual(caps.stdout.split()[-1].strip("0"), "", caps.stdout)

    def test_an_input_under_run_media_is_still_readable(self):
        if not shutil.which("bwrap"):
            msg = "bubblewrap is not installed"
            if os.environ.get("CI"):
                self.fail(msg)
            self.skipTest(msg)
        mod = load_script()
        scratch = self.dir / "scratch"
        scratch.mkdir()
        real = self.dir / "stick-file.txt"
        real.write_text("on a stick\n")
        # /run/media is usually not writable here; the sandbox makes the folders of a bound path itself,
        # so a path that does not exist on this machine stands in for a mounted stick.
        fake = "/run/media/nizho-test-user/STICK/stick-file.txt"
        self.assertFalse(os.path.exists(fake))
        got = mod.files_in(scratch, ["cat", fake])
        self.assertEqual(got, [], "a file that does not exist is not an input")
        inputs = [(fake, str(real))]
        done = subprocess.run(mod.sandbox_prefix(scratch, inputs=inputs) + ["cat", fake],
                              capture_output=True, text=True)
        self.assertEqual((done.returncode, done.stdout), (0, "on a stick\n"), done.stderr)
        # If the machine really has /run/media with files in it, one of them must convert-read too.
        for f in Path("/run/media").glob("*/*/*") if Path("/run/media").is_dir() else []:
            if f.is_file() and os.access(f, os.R_OK):
                got = mod.files_in(scratch, ["cat", str(f)])
                done = subprocess.run(mod.sandbox_prefix(scratch, inputs=got) + ["head", "-c", "1", str(f)],
                                      capture_output=True)
                self.assertEqual(done.returncode, 0, done.stderr)
                break

    def test_files_named_in_a_command_are_the_only_ones_added_back(self):
        mod = load_script()
        scratch = self.dir / "scratch"
        scratch.mkdir()
        src = self.dir / "in.txt"
        src.write_text("x")
        (scratch / "work.txt").write_text("y")
        got = mod.files_in(scratch, ["tool", "-i", str(src), "-", "--flag=" + str(src), "work.txt",
                                     "/usr/bin/env", "missing.txt", str(self.dir)])
        self.assertEqual(got, [(str(src), os.path.realpath(src))])

    def test_conversions_work_on_a_file_in_the_home_folder(self):
        """The tools only see the one file they are given (everything else under home is hidden); a file
        and a link to it, in a folder of the real home, must still convert."""
        if not any(os.path.realpath(Path.home()).startswith(d + "/") for d in load_script().USER_DATA_DIRS):
            self.skipTest("the home folder is not under a place the sandbox hides")
        folder = Path(tempfile.mkdtemp(prefix="arka-home-conv-", dir=Path.home()))
        try:
            from PIL import Image
            Image.new("RGB", (64, 48), (200, 30, 30)).save(folder / "pic.png")
            (folder / "link.png").symlink_to(folder / "pic.png")
            (folder / "other.txt").write_text("not given")
            for fmt in ("jpg", "pdf", "webp"):
                with self.subTest(fmt=fmt):
                    r = convert(fmt, str(folder / "pic.png"))
                    self.assertEqual(r.returncode, 0, r.stderr)
            r = convert("jpg", str(folder / "link.png"))
            self.assertEqual(r.returncode, 0, r.stderr)
            self.assertTrue(any(p.suffix == ".jpg" for p in folder.iterdir()))
        finally:
            shutil.rmtree(folder, ignore_errors=True)

    def noisy(self, name, fmt, size=(1600, 1200)):
        from PIL import Image
        path = self.dir / name
        Image.effect_noise(size, 40).convert("RGB").save(path, fmt, **({"quality": 95} if fmt == "JPEG" else {}))
        return path

    def test_smaller_picture_is_smaller_and_keeps_the_original(self):
        from PIL import Image
        for name, fmt in (("photo.jpg", "JPEG"), ("shot.png", "PNG"), ("snap.webp", "WEBP")):
            with self.subTest(name=name):
                src = self.noisy(name, fmt)
                before = src.read_bytes()
                r = convert("smaller-image", str(src))
                self.assertEqual(r.returncode, 0, r.stderr)
                out = self.dir / f"{src.stem} (smaller){src.suffix}"
                self.assertTrue(out.exists(), self.names())
                self.assertLess(out.stat().st_size, src.stat().st_size)
                self.assertEqual(src.read_bytes(), before)
                with Image.open(out) as im:
                    self.assertEqual(im.format, fmt)

    def test_smaller_picture_does_not_carry_camera_or_location_details(self):
        from PIL import Image
        for name, fmt in (("geo.jpg", "JPEG"), ("geo.webp", "WEBP")):
            with self.subTest(name=name):
                im = Image.effect_noise((1600, 1200), 40).convert("RGB")
                exif = Image.Exif()
                exif[0x010F] = "TestCameraMaker"
                gps = exif.get_ifd(0x8825)
                gps[1], gps[2], gps[3], gps[4] = "N", (12.0, 58.0, 30.0), "E", (77.0, 35.0, 10.0)
                src = self.dir / name
                im.save(src, fmt, quality=95, exif=exif)
                with Image.open(src) as before:
                    self.assertEqual(before.getexif().get(0x010F), "TestCameraMaker")  # it was there
                self.assertEqual(convert("smaller-image", str(src)).returncode, 0)
                with Image.open(self.dir / f"geo (smaller){src.suffix}") as out:
                    after = out.getexif()
                self.assertIsNone(after.get(0x010F))
                self.assertEqual(len(after.get_ifd(0x8825)), 0)

    def test_a_big_picture_is_scaled_down_to_2560(self):
        from PIL import Image
        src = self.noisy("huge.jpg", "JPEG", (3200, 2400))
        convert("smaller-image", str(src))
        with Image.open(self.dir / "huge (smaller).jpg") as im:
            self.assertEqual(im.size, (2560, 1920))

    def test_smaller_picture_that_cannot_shrink_is_refused_not_copied(self):
        from PIL import Image
        src = self.dir / "flat.png"
        Image.new("RGB", (8, 8), "white").save(src, optimize=True)
        mod = load_script()
        with self.assertRaisesRegex(RuntimeError, "already as small"):
            mod.convert_one(src, "smaller-image")
        self.assertEqual(self.names(), ["flat.png"])

    def fake_notifier(self):
        """A notify-send that writes what it was asked to show, and the environment that finds it."""
        bin_dir = self.dir / "bin"
        bin_dir.mkdir()
        log = self.dir / "shown.txt"
        tool = bin_dir / "notify-send"
        tool.write_text(f'#!/bin/sh\nfor a in "$@"; do title="$body"; body="$a"; done\nprintf \'%s | %s\\n\' "$title" "$body" >> {log}\n')
        tool.chmod(0o755)
        env = {k: v for k, v in os.environ.items() if k != "NIZHO_CONVERT_QUIET"}
        env["PATH"] = f"{bin_dir}:{env['PATH']}"
        return env, log

    def test_a_file_that_cannot_get_smaller_is_not_reported_as_a_failure(self):
        from PIL import Image
        src = self.dir / "flat.png"
        Image.new("RGB", (8, 8), "white").save(src, optimize=True)
        env, log = self.fake_notifier()
        r = convert("smaller", str(src), env=env)
        self.assertEqual(r.returncode, 1, r.stderr)    # no file was made, which a caller can see
        shown = log.read_text()
        self.assertIn("Already as small as this level makes it | flat.png: it is already as small as this makes it", shown)
        self.assertNotIn("Couldn't", shown + r.stderr)
        self.assertEqual(self.names(), ["bin", "flat.png", "shown.txt"])

    def test_a_file_name_gives_a_notice_no_form_of_its_own(self):
        """The desktop reads <b> and <img> in a notice. A file's name can come from anywhere."""
        env, log = self.fake_notifier()
        name = '<b>big<b> <img src="x.png"> R&D.txt'
        shown = '&lt;b&gt;big&lt;b&gt; &lt;img src="x.png"&gt; R&amp;D.txt'
        notes = self.dir / name
        notes.write_text("hello\n" * 20)
        self.assertEqual(convert("smaller", str(notes), env=env).returncode, 1)
        self.assertIn(shown, log.read_text())
        self.assertNotIn("<", log.read_text())
        log.write_text("")
        subprocess.run([sys.executable, str(SCRIPT), "--notify-wait", str(notes), "Converted"], env=env, timeout=20, check=False)
        self.assertEqual(log.read_text().strip(), f"Converted | Saved as {shown}")

    def test_a_real_failure_still_says_it_could_not_convert(self):
        env, log = self.fake_notifier()
        notes = self.dir / "notes.txt"
        notes.write_text("hello\n" * 20)
        r = convert("smaller", str(notes), env=env)
        self.assertEqual(r.returncode, 1)
        self.assertIn("Couldn't convert everything", log.read_text())

    def test_damaged_pictures_are_told_in_plain_words(self):
        """Every way a picture is read, with a file that is not a picture and with one cut short."""
        env, log = self.fake_notifier()
        good = self.noisy("good.jpg", "JPEG")
        whole = good.read_bytes()
        said = set()
        for ext, head in (("jpg", whole[:len(whole) // 2]), ("png", None), ("webp", None), ("avif", b"\0\0\0 ftypavif" + bytes(200))):
            bad = self.dir / f"broken.{ext}"
            bad.write_bytes(head or b"not a picture at all")
            to = "webp" if ext == "png" else "png"
            for args in ((to, bad), ("smaller", bad), ("resize", "50%", bad), ("rotate", bad, "right"), ("pdf-combine", good, bad)):
                if ext == "avif" and args[0] in ("smaller", "resize", "rotate"):
                    continue        # not offered for AVIF
                r = convert(*map(str, args), env=env)
                shown = log.read_text().splitlines()[-1]
                self.assertEqual(r.returncode, 1, args)
                if args[0] != "resize":        # which has never named the file
                    self.assertIn(f"broken.{ext}: ", shown, args)
                self.assertRegex(shown, r"it isn't a picture this can read$|the picture looks damaged or cut short$", args)
                said.add(shown.rsplit(": ", 1)[-1])
                for leak in ("PIL", "Error", "0x", "bytes not", str(self.dir) + "/"):
                    self.assertNotIn(leak, shown + r.stderr, args)
        self.assertEqual({s.split("| ")[-1] for s in said}, {"it isn't a picture this can read", "the picture looks damaged or cut short"})

    def test_what_the_picture_library_says_is_put_in_plain_words(self):
        from PIL import Image
        mod = load_script()
        damaged = "the picture looks damaged or cut short"
        for text in ("Truncated File Read", "image file is truncated (3 bytes not processed)", "image file is truncated",
                     "broken data stream when reading image file", "unrecognized data stream contents when reading image file"):
            self.assertEqual(mod.picture_problem(OSError(text)), damaged, text)
        self.assertEqual(mod.picture_problem(Image.DecompressionBombError("Image size (9 pixels) exceeds limit")),
                         "the picture is larger than this can open")
        # A full drive or a bug is not called a damaged picture.
        self.assertEqual(mod.picture_problem(OSError(28, "No space left on device")), "there is no space left on a drive it needed")
        self.assertEqual(mod.picture_problem(OSError("encoder error -2 when writing image file")), "the new picture could not be written")
        self.assertEqual(mod.picture_problem(ValueError("bad mode")), "something in this picture can't be handled")

    def test_smaller_picks_the_right_action_for_each_kind(self):
        pic = self.noisy("photo.jpg", "JPEG")
        txt = self.dir / "notes.txt"
        txt.write_text("hello\n" * 20)
        r = convert("smaller", str(pic), str(txt))
        self.assertEqual(r.returncode, 1)                       # the text file cannot be made smaller
        self.assertIn("photo (smaller).jpg", self.names())
        self.assertNotIn("notes (smaller).txt", self.names())

    def test_zip_any_file_leaves_the_original_and_tests_clean(self):
        import zipfile
        odd = self.dir / "weird name (1).data"
        odd.write_bytes(b"x" * 5000)
        before = odd.read_bytes()
        r = convert("zip", str(odd))
        self.assertEqual(r.returncode, 0, r.stderr)
        self.assertEqual(odd.read_bytes(), before)
        with zipfile.ZipFile(self.dir / "weird name (1).zip") as z:
            self.assertEqual(z.namelist(), ["weird name (1).data"])
            self.assertIsNone(z.testzip())
            self.assertEqual(z.read("weird name (1).data"), before)

    def test_zip_never_overwrites_and_refuses_folders_and_zips(self):
        src = self.dir / "a.txt"
        src.write_text("hi")
        (self.dir / "a.zip").write_bytes(b"mine")
        convert("zip", str(src))
        self.assertEqual((self.dir / "a.zip").read_bytes(), b"mine")
        self.assertIn("a (1).zip", self.names())
        mod = load_script()
        with self.assertRaisesRegex(RuntimeError, "isn't a file"):
            mod.convert_one(self.dir, "zip")
        with self.assertRaisesRegex(RuntimeError, "already a ZIP"):
            mod.convert_one(self.dir / "a (1).zip", "zip")

    @unittest.skipUnless(shutil.which("soffice"), "needs LibreOffice (Nizho has it)")
    def test_word_to_pdf_and_pdf_back_to_word(self):
        import re
        import zipfile
        txt = self.dir / "doc.txt"
        txt.write_text("Nizho test document\n\nA paragraph of real text that should survive the trip.\n")
        subprocess.run([*OFFICE, "--convert-to", "docx", "--outdir", str(self.dir), str(txt)],
                       capture_output=True, check=True)
        docx = self.dir / "doc.docx"
        self.assertTrue(docx.exists())
        r = convert("pdf", str(docx))
        self.assertEqual(r.returncode, 0, r.stderr)
        pdf = self.dir / "doc.pdf"
        self.assertTrue(pdf.read_bytes().startswith(b"%PDF"))
        text = subprocess.run(["pdftotext", str(pdf), "-"], capture_output=True, text=True).stdout
        self.assertIn("real text that should survive", " ".join(text.split()))
        docx.unlink()
        r = convert("docx", str(pdf))
        self.assertEqual(r.returncode, 0, r.stderr)
        xml = zipfile.ZipFile(self.dir / "doc.docx").read("word/document.xml").decode()
        self.assertIn("real text that should survive", " ".join(re.sub(r"<[^>]+>", " ", xml).split()))
        self.assertFalse(any(n.startswith(".nizho-convert-") for n in self.names()))

    @unittest.skipUnless(shutil.which("soffice"), "needs LibreOffice (Nizho has it)")
    def test_plain_text_becomes_word_pdf_and_odt_with_its_words_and_accents(self):
        import re
        import zipfile
        line = "Café notes: naïve text that should survive"
        (self.dir / "notes.txt").write_text(line + "\n\nSecond paragraph.\n", encoding="utf-8")
        (self.dir / "old.txt").write_bytes("Résumé from an old Windows machine\n".encode("cp1252"))
        for fmt in ("docx", "pdf", "odt"):
            r = convert(fmt, str(self.dir / "notes.txt"))
            self.assertEqual(r.returncode, 0, r.stderr)
        words = lambda xml: " ".join(re.sub(r"<[^>]+>", " ", xml).split())
        self.assertIn(line, words(zipfile.ZipFile(self.dir / "notes.docx").read("word/document.xml").decode()))
        self.assertIn(line, words(zipfile.ZipFile(self.dir / "notes.odt").read("content.xml").decode()))
        pdf_text = subprocess.run(["pdftotext", str(self.dir / "notes.pdf"), "-"], capture_output=True, text=True).stdout
        self.assertIn(line, " ".join(pdf_text.split()))
        # text that is not UTF-8 is read as Windows-1252, so its accents survive too
        r = convert("docx", str(self.dir / "old.txt"))
        self.assertEqual(r.returncode, 0, r.stderr)
        self.assertIn("Résumé from an old Windows machine",
                      words(zipfile.ZipFile(self.dir / "old.docx").read("word/document.xml").decode()))
        self.assertTrue((self.dir / "notes.txt").exists())   # the original stays
        self.assertFalse(any(n.startswith(".nizho-convert-") for n in self.names()))

    @unittest.skipUnless(shutil.which("soffice"), "needs LibreOffice (Nizho has it)")
    def test_a_scanned_pdf_is_refused_to_word_with_a_plain_reason(self):
        from PIL import Image
        scan = self.dir / "scan.pdf"
        Image.new("RGB", (600, 800), "white").save(scan, "PDF")
        mod = load_script()
        with self.assertRaisesRegex(RuntimeError, "looks scanned"):
            mod.convert_one(scan, "docx")
        self.assertEqual(self.names(), ["scan.pdf"])

    @unittest.skipUnless(shutil.which("soffice"), "needs LibreOffice (Nizho has it)")
    def test_a_spreadsheet_becomes_a_pdf(self):
        csv = self.dir / "data.csv"
        csv.write_text("name,score\nana,9\nravi,7\n")
        subprocess.run([*OFFICE, "--convert-to", "xlsx", "--outdir", str(self.dir), str(csv)],
                       capture_output=True, check=True)
        r = convert("pdf", str(self.dir / "data.xlsx"))
        self.assertEqual(r.returncode, 0, r.stderr)
        self.assertTrue((self.dir / "data.pdf").read_bytes().startswith(b"%PDF"))

    @unittest.skipUnless(shutil.which("soffice"), "needs LibreOffice (Nizho has it)")
    def test_documents_convert_in_a_folder_with_a_space_in_its_name(self):
        folder = self.dir / "My reports"
        folder.mkdir()
        (folder / "notes.txt").write_text("Words kept from a folder with a space\n")
        r = convert("odt", str(folder / "notes.txt"))        # plain text, read by LibreOffice
        self.assertEqual(r.returncode, 0, r.stderr)
        (folder / "notes.txt").unlink()
        r = convert("pdf", str(folder / "notes.odt"))        # an office file
        self.assertEqual(r.returncode, 0, r.stderr)
        r = convert("docx", str(folder / "notes.pdf"))       # PDF back to Word
        self.assertEqual(r.returncode, 0, r.stderr)
        self.assertEqual(sorted(p.name for p in folder.iterdir()), ["notes.docx", "notes.odt", "notes.pdf"])

    @unittest.skipUnless(shutil.which("soffice"), "needs LibreOffice (Nizho has it)")
    def test_every_office_type_converts_whatever_its_folder_is_called(self):
        made = self.dir / "made"
        made.mkdir()
        (made / "a.txt").write_text("Words kept\n")
        (made / "b.csv").write_text("name,score\nana,9\n")
        (made / "c.fodp").write_text(
            '<?xml version="1.0"?><office:document xmlns:office="urn:oasis:names:tc:opendocument:xmlns:office:1.0"'
            ' xmlns:draw="urn:oasis:names:tc:opendocument:xmlns:drawing:1.0" office:version="1.3"'
            ' office:mimetype="application/vnd.oasis.opendocument.presentation"><office:body><office:presentation>'
            '<draw:page draw:name="One"/></office:presentation></office:body></office:document>')
        sources = {"a.txt": ["doc", "docx", "odt", "rtf"], "b.csv": ["ods", "xls", "xlsx"], "c.fodp": ["odp", "ppt", "pptx"]}
        for src, exts in sources.items():
            for ext in exts:
                # one after another: LibreOffice runs once at a time for each profile
                subprocess.run([*OFFICE, "--convert-to", ext, "--outdir", str(made), str(made / src)],
                               capture_output=True, check=True)
        docs = [made / f"{Path(src).stem}.{ext}" for src, exts in sources.items() for ext in exts]
        self.assertEqual(len(docs), 10)
        # every type in the first folder, then one file in each of the others
        folders = {"Q%20report": docs}
        for name in ("Cost%24", "Cost$", "a;b", "C# project", "Why?", "x&y", "50% off", "-draft"):
            folders[name] = [made / "a.odt"]
        for name, files in folders.items():
            folder = self.dir / name
            folder.mkdir()
            for doc in files:
                with self.subTest(folder=name, type=doc.suffix):
                    shutil.copyfile(doc, folder / f"-x{doc.suffix}")     # a name that starts like an option
                    r = convert("pdf", str(folder / f"-x{doc.suffix}"))
                    self.assertEqual(r.returncode, 0, r.stderr)
                    self.assertTrue((folder / "-x.pdf").read_bytes().startswith(b"%PDF"))
                    (folder / "-x.pdf").unlink()
                    (folder / f"-x{doc.suffix}").unlink()
            with self.subTest(folder=name, left_behind=True):
                self.assertEqual([p.name for p in folder.iterdir() if p.name.startswith(".")], [])

    @unittest.skipUnless("libmp3lame" in encoders(), "this ffmpeg has no MP3 encoder (Nizho's does)")
    def test_smaller_sound_is_an_mp3_and_a_small_mp3_is_refused(self):
        wav = self.dir / "tone.wav"
        ffmpeg("-f", "lavfi", "-i", "sine=frequency=440:duration=3", str(wav))
        r = convert("smaller-audio", str(wav))
        self.assertEqual(r.returncode, 0, r.stderr)
        out = self.dir / "tone (smaller).mp3"
        self.assertLess(out.stat().st_size, wav.stat().st_size)
        mod = load_script()
        with self.assertRaisesRegex(RuntimeError, "already as small"):
            mod.convert_one(out, "smaller-audio")

    @unittest.skipUnless("libopenh264" in encoders(), "this ffmpeg has no H.264 encoder (Nizho's does)")
    def test_smaller_video_is_an_mp4_no_wider_than_1280(self):
        src = self.dir / "clip.mkv"
        ffmpeg("-f", "lavfi", "-i", "testsrc2=size=1920x1080:rate=24:duration=2", "-c:v", "mpeg4", "-q:v", "1", str(src))
        r = convert("smaller-video", str(src))
        self.assertEqual(r.returncode, 0, r.stderr)
        out = self.dir / "clip (smaller).mp4"
        self.assertTrue(out.exists(), self.names())
        width = subprocess.run(["ffprobe", "-v", "error", "-select_streams", "v:0", "-show_entries",
                                "stream=width", "-of", "csv=p=0", str(out)], capture_output=True, text=True).stdout.strip()
        self.assertEqual(width, "1280")

class DetailGroupsTest(unittest.TestCase):
    """How hidden details are grouped for the edit window, on fields mat2 really reported."""

    @classmethod
    def setUpClass(cls):
        cls.mod = load_script()

    def groups(self, fields):
        return {g: [n for n, _ in rows] for g, rows in self.mod.group_details(fields)["groups"]}

    def test_a_video_lists_its_encoder_not_its_container_structure(self):
        # mat2's fields for an MP4 that ffmpeg made (Fedora 44, 2026-11-06).
        fields = [("TimeScale", "44100"), ("Encoder", "Lavf63.1.101"), ("MajorBrand", "MP4 Base Media v1"),
                  ("MinorVersion", "0.2.0"), ("CompatibleBrands", "['isom', 'mp41']"), ("MediaDataSize", "4346970"),
                  ("MediaDataOffset", "48"), ("MovieHeaderVersion", "0"), ("PreferredRate", "1"),
                  ("NextTrackID", "3"), ("TrackHeaderVersion", "0"), ("TrackID", "1"), ("TrackLayer", "0"),
                  ("GraphicsMode", "srcCopy"), ("CompressorID", "avc1"), ("CompressorName", "Lavc63.1.101 libx264"),
                  ("PixelAspectRatio", "1:1"), ("BufferSize", "0"), ("MaxBitrate", "2828597"),
                  ("AverageBitrate", "0"), ("MediaHeaderVersion", "0"), ("HandlerDescription", "SoundHandler"),
                  ("HandlerType", "Metadata"), ("HandlerVendorID", "Apple"), ("Rotation", "0")]
        self.assertEqual(self.groups(fields), {"Software": ["Encoder", "CompressorName"]})
        self.assertEqual(self.mod.group_details(fields)["total"], 25)          # all are still removed

    def test_dates_are_moments_not_every_name_with_time(self):
        got = self.groups([("DateTimeOriginal", "2026:11:04 09:12:00"), ("CreateDate", "2026:11:04"),
                           ("OffsetTime", "+05:30"), ("ExposureTime", "1/120"), ("TimeScale", "600")])
        self.assertEqual(got["Dates"], ["DateTimeOriginal", "CreateDate", "OffsetTime"])
        self.assertNotIn("ExposureTime", got["Dates"])

    def test_mp3_frames_are_grouped_by_what_they_say(self):
        got = self.groups([("TPE1", "R. Kumar"), ("TDRC", "2026"), ("TSSE", "Lavf63.1.101"), ("TIT2", "Board call")])
        self.assertEqual(got, {"People": ["TPE1"], "Dates": ["TDRC"], "Software": ["TSSE"], "Other": ["TIT2"]})

    def test_a_photo_groups_location_camera_and_software(self):
        got = self.groups([("GPSLatitude", "13 deg 4' 52.00\" N"), ("Make", "Pixel"), ("Model", "Pixel 8"),
                           ("Software", "HDR+ 1.0"), ("Artist", "R. Kumar")])
        self.assertEqual(list(got), ["Location", "Camera or device", "People", "Software"])


class FinishedTitleTest(unittest.TestCase):
    """The pop-up that says a job is done must name the job, whichever way the wheel or the menu asked for it."""

    @classmethod
    def setUpClass(cls):
        cls.mod = load_script()

    def test_every_make_smaller_action_says_made_smaller(self):
        for fmt in ("smaller", "smaller-image", "smaller-pdf", "smaller-audio", "smaller-video"):
            with self.subTest(fmt=fmt):
                self.assertEqual(self.mod.done_title(fmt), "Made smaller")

    def test_zip_and_clean_keep_their_own_titles(self):
        self.assertEqual(self.mod.done_title("zip"), "Zipped")
        self.assertEqual(self.mod.done_title("clean"), "Removed hidden details")

    def test_a_format_change_says_converted(self):
        for fmt in ("png", "jpg", "pdf", "mp3", "mp4", "docx"):
            with self.subTest(fmt=fmt):
                self.assertEqual(self.mod.done_title(fmt), "Converted")


class ZipAndLevelsTest(unittest.TestCase):
    """ZIP together and the Make smaller levels. Own class: the helpers below are the main class's."""
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.dir = Path(self.tmp.name)

    def tearDown(self):
        self.tmp.cleanup()

    def names(self):
        return sorted(p.name for p in self.dir.iterdir())

    def png(self, name="pic.png", mode="RGBA"):
        from PIL import Image
        path = self.dir / name
        Image.new(mode, (64, 48), (200, 30, 30, 0) if mode == "RGBA" else (200, 30, 30)).save(path)
        return path

    # ---- ZIP together: several files and folders in ONE archive -------------------------

    def zipped(self, name, folder=None):
        import zipfile
        z = zipfile.ZipFile((folder or self.dir) / name)
        self.assertIsNone(z.testzip())
        return z

    def test_zip_together_skips_a_picked_link_instead_of_following_it(self):
        import zipfile
        secret = Path(tempfile.mkdtemp())
        try:
            (secret / "key.txt").write_text("private")
            link = self.dir / "notes"
            link.symlink_to(secret)
            doc = self.dir / "report.txt"
            doc.write_text("hello")
            done = convert("zip-all", str(link), str(doc))
            self.assertEqual(done.returncode, 0, done.stderr)
            zips = list(self.dir.glob("*.zip"))
            self.assertEqual(len(zips), 1)                       # saved here, not beside the link's target
            with zipfile.ZipFile(zips[0]) as z:
                self.assertEqual(z.namelist(), ["report.txt"])  # the link's target is not in it
            self.assertEqual(list(secret.glob("*.zip")), [])
        finally:
            shutil.rmtree(secret)

    def test_zip_together_makes_one_archive_and_leaves_every_original(self):
        a = self.dir / "notes.txt"; a.write_text("hello " * 400)
        b = self.png("pic.png")
        c = self.dir / "doc.pdf"; c.write_bytes(b"%PDF-1.4 not really")
        before = {x.name: x.read_bytes() for x in (a, b, c)}
        r = convert("zip-all", str(a), str(b), str(c))
        self.assertEqual(r.returncode, 0, r.stderr)
        self.assertEqual(self.names().count("notes and 2 more.zip"), 1)
        self.assertEqual([n for n in self.names() if n.endswith(".zip")], ["notes and 2 more.zip"])
        z = self.zipped("notes and 2 more.zip")
        self.assertEqual(sorted(z.namelist()), ["doc.pdf", "notes.txt", "pic.png"])
        for name, data in before.items():
            self.assertEqual(z.read(name), data)
            self.assertEqual((self.dir / name).read_bytes(), data)

    def test_zip_together_names_two_items_after_both(self):
        a = self.dir / "a.txt"; a.write_text("a")
        b = self.dir / "b.txt"; b.write_text("b")
        self.assertEqual(convert("zip-all", str(a), str(b)).returncode, 0)
        self.assertIn("a and b.zip", self.names())

    def test_zip_together_keeps_two_files_with_the_same_name(self):
        (self.dir / "one").mkdir(); (self.dir / "two").mkdir()
        x = self.dir / "one" / "photo.jpg"; x.write_bytes(b"first")
        y = self.dir / "two" / "photo.jpg"; y.write_bytes(b"second")
        self.assertEqual(convert("zip-all", str(x), str(y)).returncode, 0)
        z = self.zipped("photo and photo.zip", self.dir / "one")
        self.assertEqual(sorted(z.namelist()), ["photo (1).jpg", "photo.jpg"])
        self.assertEqual(sorted([z.read("photo.jpg"), z.read("photo (1).jpg")]), [b"first", b"second"])

    def test_zip_together_takes_folders_whole_and_does_not_follow_links(self):
        outside = self.dir / "outside"; outside.mkdir()
        (outside / "secret.txt").write_text("not mine to include")
        pack = self.dir / "pack"; (pack / "sub").mkdir(parents=True); (pack / "empty").mkdir()
        (pack / "a.txt").write_text("a"); (pack / "sub" / "b.txt").write_text("b")
        os.symlink(outside / "secret.txt", pack / "link.txt")
        os.symlink(outside, pack / "linkdir")
        lone = self.dir / "lone.txt"; lone.write_text("lone")
        self.assertEqual(convert("zip-all", str(pack), str(lone)).returncode, 0)
        z = self.zipped("pack and lone.zip")
        names = sorted(z.namelist())
        self.assertEqual(names, ["lone.txt", "pack/a.txt", "pack/empty/", "pack/sub/b.txt"])
        self.assertFalse(any("secret" in n or "link" in n for n in names))

    def test_zip_together_never_overwrites_and_never_packs_itself(self):
        a = self.dir / "a.txt"; a.write_text("a")
        b = self.dir / "b.txt"; b.write_text("b")
        (self.dir / "a and b.zip").write_bytes(b"mine")
        self.assertEqual(convert("zip-all", str(a), str(b)).returncode, 0)
        self.assertEqual((self.dir / "a and b.zip").read_bytes(), b"mine")
        self.assertIn("a and b (1).zip", self.names())
        # a folder zipped together with a file that sits inside it must not swallow the working folder
        box = self.dir / "box"; box.mkdir(); inner = box / "in.txt"; inner.write_text("in")
        self.assertEqual(convert("zip-all", str(inner), str(box)).returncode, 0)
        z = self.zipped("in and box.zip", box)
        self.assertTrue(all(".nizho-convert" not in n for n in z.namelist()))
        self.assertEqual([p.name for p in self.dir.iterdir() if p.name.startswith(".nizho-convert")], [])

    def test_zip_together_needs_two_items_and_says_so_for_a_missing_one(self):
        a = self.dir / "a.txt"; a.write_text("a")
        self.assertEqual(convert("zip-all", str(a)).returncode, 2)
        self.assertEqual(convert("zip-all", str(a), str(self.dir / "gone.txt")).returncode, 1)
        self.assertEqual([n for n in self.names() if n.endswith(".zip")], [])

    def test_zip_together_stores_packed_formats_and_squeezes_the_rest(self):
        import zipfile
        t = self.dir / "text.txt"; t.write_text("squeeze me " * 2000)
        j = self.dir / "photo.jpg"; j.write_bytes(os.urandom(4096))
        self.assertEqual(convert("zip-all", str(t), str(j)).returncode, 0)
        z = self.zipped("text and photo.zip")
        self.assertEqual(z.getinfo("photo.jpg").compress_type, zipfile.ZIP_STORED)
        self.assertEqual(z.getinfo("text.txt").compress_type, zipfile.ZIP_DEFLATED)
        self.assertLess(z.getinfo("text.txt").compress_size, z.getinfo("text.txt").file_size // 4)

    def test_zip_together_is_documented_in_the_script_help(self):
        self.assertIn("nizho-convert zip-all", SCRIPT.read_text().split('"""')[1])


    # ---- Make smaller: how much to give up (light, medium, strong) ---------------------

    def big_noisy_jpeg(self, name="big.jpg"):
        from PIL import Image
        path = self.dir / name
        Image.frombytes("RGB", (3000, 2000), os.urandom(3000 * 2000 * 3)).save(path, "JPEG", quality=95)
        return path

    def test_smaller_levels_step_down_in_size_and_in_dimensions(self):
        from PIL import Image
        src = self.big_noisy_jpeg()
        sizes, sides = {}, {}
        for level, limit in (("light", 2560), ("medium", 1920), ("strong", 1280)):
            r = convert(f"smaller:{level}", str(src))
            self.assertEqual(r.returncode, 0, r.stderr)
            made = sorted(self.dir.glob("big (smaller)*.jpg"), key=lambda p: p.stat().st_mtime_ns)[-1]
            sizes[level] = made.stat().st_size
            with Image.open(made) as im:
                sides[level] = max(im.size)
            self.assertLessEqual(sides[level], limit)
            self.assertGreater(sides[level], limit - 5)   # scaled to the limit, not further
        self.assertGreater(sizes["light"], sizes["medium"])
        self.assertGreater(sizes["medium"], sizes["strong"])
        self.assertLess(sizes["light"], src.stat().st_size)

    def test_smaller_with_no_level_is_exactly_light(self):
        src = self.big_noisy_jpeg()
        convert("smaller", str(src))
        plain = (self.dir / "big (smaller).jpg").read_bytes()
        convert("smaller:light", str(src))
        self.assertEqual((self.dir / "big (smaller) (1).jpg").read_bytes(), plain)

    def test_smaller_refuses_an_unknown_level_and_makes_nothing(self):
        src = self.big_noisy_jpeg()
        r = convert("smaller:tiny", str(src))
        self.assertEqual(r.returncode, 2)
        self.assertIn("light, medium, strong", r.stderr)
        self.assertEqual([n for n in self.names() if "smaller" in n], [])

    @unittest.skipUnless(shutil.which("gs"), "needs Ghostscript (Nizho has it)")
    def test_a_pdf_of_phone_photos_gets_smaller_at_every_level(self):
        # 3000x2000 JPEGs placed at 200 dpi: Ghostscript's plain "ebook" setting passes them through.
        from PIL import Image
        import random
        rng = random.Random(3)
        def photo():
            base = Image.frombytes("RGB", (300, 200), rng.randbytes(180000)).resize((3000, 2000), Image.BICUBIC)
            return Image.blend(base, Image.frombytes("RGB", (3000, 2000), rng.randbytes(18000000)), 0.12)
        pdf = self.dir / "photos.pdf"
        photo().save(pdf, "PDF", save_all=True, append_images=[photo()], resolution=200, quality=92)
        sizes = [pdf.stat().st_size]
        for level in ("light", "medium", "strong"):
            r = convert(f"smaller:{level}", str(pdf))
            self.assertEqual(r.returncode, 0, f"{level}: {r.stderr}")
            made = max(self.dir.glob("photos (smaller)*.pdf"), key=lambda p: p.stat().st_mtime_ns)
            sizes.append(made.stat().st_size)
        for bigger, smaller in zip(sizes, sizes[1:]):
            self.assertLess(smaller, bigger * 0.9, sizes)

    @unittest.skipUnless(shutil.which("gs"), "needs Ghostscript (Nizho has it)")
    def test_smaller_pdf_levels_step_down(self):
        from PIL import Image, ImageFilter
        pdf = self.dir / "scan.pdf"
        # Photo-like: a smooth colour field with fine grain. (Pure random noise is not what real pages hold,
        # and Ghostscript treats it oddly at the lowest setting.)
        w, h = 2400, 1800
        field = Image.effect_mandelbrot((w, h), (-2.2, -1.5, 1.0, 1.5), 80).convert("RGB").filter(ImageFilter.GaussianBlur(6))
        grain = Image.frombytes("RGB", (w, h), os.urandom(w * h * 3)).filter(ImageFilter.GaussianBlur(1.2))
        Image.blend(field, grain, 0.25).save(pdf, "PDF", resolution=300)
        sizes = {}
        for level in ("light", "medium", "strong"):
            self.assertEqual(convert(f"smaller:{level}", str(pdf)).returncode, 0)
            made = sorted(self.dir.glob("scan (smaller)*.pdf"), key=lambda p: p.stat().st_mtime_ns)[-1]
            sizes[level] = made.stat().st_size
            self.assertTrue(made.read_bytes().startswith(b"%PDF"))
        self.assertGreaterEqual(sizes["light"], sizes["medium"])
        self.assertGreater(sizes["medium"], sizes["strong"])
        self.assertLess(sizes["strong"], pdf.stat().st_size)

    def test_smaller_sound_and_video_settings_step_down_and_light_is_unchanged(self):
        mod = load_script()
        self.assertEqual(mod.smaller_audio_opts("light"), ["-vn", "-c:a", "libmp3lame", "-q:a", "5"])
        quality = [int(mod.smaller_audio_opts(l)[-1]) for l in mod.QUALITY_LEVELS]
        self.assertEqual(quality, sorted(quality))              # a higher lame quality number is a smaller file
        self.assertEqual(len(set(quality)), 3)
        def pick(opts, flag):
            return opts[opts.index(flag) + 1]
        widths = [int(pick(mod.smaller_video_opts(l), "-vf").split("min(")[1].split(",")[0]) for l in mod.QUALITY_LEVELS]
        rates = [int(pick(mod.smaller_video_opts(l), "-b:v").rstrip("k")) for l in mod.QUALITY_LEVELS]
        sound = [int(pick(mod.smaller_video_opts(l), "-b:a").rstrip("k")) for l in mod.QUALITY_LEVELS]
        for series in (widths, rates, sound):
            self.assertEqual(series, sorted(series, reverse=True))
            self.assertEqual(len(set(series)), 3)
        self.assertEqual(widths[0], 1280)                        # light keeps the old 1280 px limit
        self.assertEqual(rates[0], 1500)


def tone_power(path, start, length, freq):
    """How strong one frequency is in part of a file (Goertzel, mono 16 kHz), with no extra libraries."""
    import array
    import math
    raw = subprocess.run(["ffmpeg", "-loglevel", "error", "-ss", str(start), "-t", str(length), "-i", str(path),
                          "-ac", "1", "-ar", "16000", "-f", "s16le", "-"], capture_output=True, check=True).stdout
    samples = array.array("h", raw)
    coeff = 2 * math.cos(2 * math.pi * freq / 16000)
    s1 = s2 = 0.0
    for x in samples:
        s1, s2 = x / 32768 + coeff * s1 - s2, s1
    return (s1 * s1 + s2 * s2 - coeff * s1 * s2) / max(1, len(samples)) ** 2


def frame_pixel(path, at, xy):
    from PIL import Image
    with tempfile.TemporaryDirectory() as d:
        out = Path(d) / "f.png"
        subprocess.run(["ffmpeg", "-loglevel", "error", "-ss", str(at), "-i", str(path), "-frames:v", "1", str(out)],
                       check=True)
        with Image.open(out) as im:
            return im.convert("RGB").getpixel(xy)


def media_info(path):
    out = subprocess.run(["ffprobe", "-v", "error", "-show_entries", "format=duration:stream=codec_type,width,height",
                          "-of", "json", str(path)], capture_output=True, text=True, check=True).stdout
    import json
    data = json.loads(out)
    video = next((st for st in data["streams"] if st["codec_type"] == "video"), {})
    return (float(data["format"]["duration"]), video.get("width"), video.get("height"),
            any(st["codec_type"] == "audio" for st in data["streams"]))


WEBM_OK = "libvpx-vp9" in encoders() and "libopus" in encoders()


class MediaEditTest(unittest.TestCase):
    """The edits the edit wheel added on 2026-11-05: annotate, video crop and redact, split, join and bleep."""

    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.dir = Path(self.tmp.name)

    def tearDown(self):
        self.tmp.cleanup()

    def made(self, label):
        found = [p for p in self.dir.iterdir() if f"({label})" in p.name]
        self.assertEqual(len(found), 1, f"expected one ({label}) file, have {sorted(p.name for p in self.dir.iterdir())}")
        return found[0]

    def video(self, name="clip.webm", size="320x240", seconds=4, sound=True):
        path = self.dir / name
        args = ["-f", "lavfi", "-i", f"testsrc=size={size}:rate=25:duration={seconds}"]
        if sound:
            args += ["-f", "lavfi", "-i", f"sine=frequency=300:duration={seconds}", "-c:a", "libopus", "-shortest"]
        ffmpeg(*args, "-c:v", "libvpx-vp9", "-b:v", "300k", str(path))
        return path

    def sound(self, name="talk.mp3", freq=300, seconds=5):
        path = self.dir / name
        ffmpeg("-f", "lavfi", "-i", f"sine=frequency={freq}:duration={seconds}", str(path))
        return path

    def test_annotate_draws_every_shape_and_keeps_the_original(self):
        from PIL import Image
        src = self.dir / "shot.png"
        Image.new("RGB", (200, 120), (255, 255, 255)).save(src)
        shapes = ('[{"t":"box","c":"#00FF00","w":4,"p":[10,10,50,40]},'
                  '{"t":"highlight","c":"#FF0000","w":1,"p":[100,60,60,40]},'
                  '{"t":"pen","c":"#0000FF","w":6,"p":[20,100,80,100]},'
                  '{"t":"arrow","c":"#000000","w":4,"p":[120,20,190,20]},'
                  '{"t":"text","c":"#000000","w":20,"p":[100,90],"s":"Hi"}]')
        done = convert("annotate", str(src), shapes)
        self.assertEqual(done.returncode, 0, done.stderr)
        with Image.open(self.made("annotated")) as im:
            out = im.convert("RGB")
        self.assertEqual(out.getpixel((11, 30)), (0, 255, 0))          # the box's edge
        self.assertEqual(out.getpixel((35, 30)), (255, 255, 255))      # inside the box: not filled
        r, g, b = out.getpixel((130, 70))                               # the highlight is see-through
        self.assertTrue(r == 255 and 100 < g < 255 and g == b, (r, g, b))
        self.assertEqual(out.getpixel((50, 100)), (0, 0, 255))         # the pen line
        self.assertEqual(out.getpixel((188, 20)), (0, 0, 0))           # the arrow's head
        with Image.open(src) as im:
            self.assertEqual(im.getpixel((11, 30)), (255, 255, 255))  # the original is untouched

    def test_annotate_rejects_bad_drawings(self):
        from PIL import Image
        src = self.dir / "shot.png"
        Image.new("RGB", (50, 50)).save(src)
        for bad in ("not json", "[]", '[{"t":"blob","c":"#000000","w":2,"p":[1,1]}]',
                    '[{"t":"pen","c":"red","w":2,"p":[1,1]}]', '[{"t":"box","c":"#000000","w":2,"p":[1,1]}]',
                    '[{"t":"text","c":"#000000","w":2,"p":[1,1],"s":""}]'):
            done = convert("annotate", str(src), bad)
            self.assertNotEqual(done.returncode, 0, bad)
        self.assertEqual(sorted(p.name for p in self.dir.iterdir()), ["shot.png"])  # nothing half-made is left

    @unittest.skipUnless(WEBM_OK, "ffmpeg has no VP9/Opus encoder here")
    def test_video_crop_keeps_the_box_in_even_pixels(self):
        src = self.video()
        done = convert("crop", str(src), "11", "21", "201", "151")
        self.assertEqual(done.returncode, 0, done.stderr)
        seconds, w, h, sound = media_info(self.made("cropped"))
        self.assertEqual((w, h), (200, 150))
        self.assertTrue(sound)
        self.assertAlmostEqual(seconds, 4, delta=0.2)
        self.assertNotEqual(convert("crop", str(src), "300", "0", "100", "100").returncode, 0)  # outside the picture

    @unittest.skipUnless(WEBM_OK, "ffmpeg has no VP9/Opus encoder here")
    def test_video_redact_blacks_out_only_while_asked(self):
        src = self.video()
        done = convert("redact", str(src), "--between", "1", "2", "0", "0", "100", "80")
        self.assertEqual(done.returncode, 0, done.stderr)
        out = self.made("redacted")
        self.assertEqual(frame_pixel(out, 1.5, (50, 40)), (0, 0, 0))
        self.assertNotEqual(frame_pixel(out, 0.5, (50, 40)), (0, 0, 0))
        self.assertNotEqual(frame_pixel(out, 2.5, (50, 40)), (0, 0, 0))
        self.assertNotEqual(frame_pixel(out, 1.5, (200, 150)), (0, 0, 0))  # outside the box

    @unittest.skipUnless(WEBM_OK, "ffmpeg has no VP9/Opus encoder here")
    def test_video_redact_removes_the_title_and_other_details(self):
        plain = self.video("plain.webm")
        src = self.dir / "titled.webm"
        ffmpeg("-i", str(plain), "-c", "copy", "-metadata", "title=Account 4471 2290", "-metadata", "comment=secret", str(src))
        done = convert("redact", str(src), "0", "0", "40", "40")
        self.assertEqual(done.returncode, 0, done.stderr)
        tags = subprocess.run(["ffprobe", "-v", "error", "-show_entries", "format_tags", "-of", "json",
                               str(self.made("redacted"))], capture_output=True, text=True).stdout
        self.assertNotIn("4471", tags)
        self.assertNotIn("secret", tags)

    @unittest.skipUnless(WEBM_OK, "ffmpeg has no VP9/Opus encoder here")
    def test_video_redact_covers_odd_edges_completely(self):
        src = self.video()
        done = convert("redact", str(src), "101", "51", "51", "41")   # columns 101-151, rows 51-91
        self.assertEqual(done.returncode, 0, done.stderr)
        out = self.made("redacted")
        for xy in ((101, 51), (151, 51), (101, 91), (151, 91)):     # every corner pixel is covered
            self.assertLess(max(frame_pixel(out, 1, xy)), 16, xy)      # black, give or take compression noise

    @unittest.skipUnless(WEBM_OK, "ffmpeg has no VP9/Opus encoder here")
    def test_a_sideways_phone_video_is_measured_upright(self):
        src = self.video("flat.webm", sound=False)
        turned = self.dir / "phone.mp4"
        ffmpeg("-display_rotation", "90", "-i", str(src), "-c", "copy", str(turned))
        mod = load_script()
        scratch = Path(tempfile.mkdtemp(dir=self.dir))
        info = mod.probe(scratch, str(turned))
        self.assertEqual((info["width"], info["height"]), (240, 320))  # as the frame is shown and filtered

    def test_split_a_song_with_cover_art(self):
        from PIL import Image
        cover = self.dir / "cover.png"
        Image.new("RGB", (64, 64), (200, 40, 40)).save(cover)
        plain = self.sound("plain.mp3")
        song = self.dir / "song.mp3"
        ffmpeg("-i", str(plain), "-i", str(cover), "-map", "0:a", "-map", "1:v", "-c:a", "copy", "-c:v", "png",
               "-disposition:v", "attached_pic", str(song))
        done = convert("split-media", str(song), "2")
        self.assertEqual(done.returncode, 0, done.stderr)
        self.assertAlmostEqual(media_info(self.made("part 1"))[0], 2, delta=0.2)
        self.assertAlmostEqual(media_info(self.made("part 2"))[0], 3, delta=0.2)

    @unittest.skipUnless("libopenh264" in encoders(), "MOV and AVI are saved as MP4, which needs openh264 (Nizho has it)")
    def test_trim_a_mov_saves_an_mp4(self):
        mov = self.dir / "clip.mov"
        ffmpeg("-f", "lavfi", "-i", "testsrc=size=320x240:rate=25:duration=4", "-c:v", "mpeg4", str(mov))
        done = convert("trim", str(mov), "1", "3")
        self.assertEqual(done.returncode, 0, done.stderr)
        out = self.dir / "clip (trimmed).mp4"
        self.assertAlmostEqual(media_info(out)[0], 2, delta=0.2)

    @unittest.skipUnless(WEBM_OK, "ffmpeg has no VP9/Opus encoder here")
    def test_split_media_makes_two_parts_that_add_up(self):
        src = self.video()
        done = convert("split-media", str(src), "1.5")
        self.assertEqual(done.returncode, 0, done.stderr)
        first, second = media_info(self.made("part 1"))[0], media_info(self.made("part 2"))[0]
        self.assertAlmostEqual(first, 1.5, delta=0.15)
        self.assertAlmostEqual(first + second, 4, delta=0.2)
        self.assertNotEqual(convert("split-media", str(src), "9").returncode, 0)  # after the end

    @unittest.skipUnless(WEBM_OK, "ffmpeg has no VP9/Opus encoder here")
    def test_join_videos_fits_the_second_inside_the_first_and_adds_silence(self):
        a = self.video("a.webm")
        b = self.video("b.webm", size="640x360", seconds=2, sound=False)
        done = convert("join-media", str(a), str(b))
        self.assertEqual(done.returncode, 0, done.stderr)
        out = self.made("joined")
        seconds, w, h, sound = media_info(out)
        self.assertEqual((w, h), (320, 240))
        self.assertTrue(sound)
        self.assertAlmostEqual(seconds, 6, delta=0.3)
        self.assertEqual(frame_pixel(out, 5, (160, 5)), (0, 0, 0))     # a 16:9 clip in 4:3 gets bars, not stretching
        self.assertNotEqual(convert("join-media", str(a), str(self.sound())).returncode, 0)  # video with sound

    @unittest.skipUnless(WEBM_OK, "ffmpeg has no VP9/Opus encoder here")
    def test_join_with_the_silent_video_first(self):
        quiet = self.video("a.webm", seconds=2, sound=False)
        loud = self.video("b.webm", seconds=2)
        done = convert("join-media", str(quiet), str(loud))
        self.assertEqual(done.returncode, 0, done.stderr)
        seconds, w, h, sound = media_info(self.made("joined"))
        self.assertAlmostEqual(seconds, 4, delta=0.3)
        self.assertTrue(sound)
        self.assertGreater(tone_power(self.made("joined"), 2.5, 1, 300), 1e-6)   # the second file's sound is there

    def test_overlapping_bleep_parts_are_one_beep(self):
        src = self.sound()
        done = convert("bleep", str(src), "1", "2.5", "2", "3")
        self.assertEqual(done.returncode, 0, done.stderr)
        out = self.made("bleeped")
        self.assertGreater(tone_power(out, 2.1, 0.3, 1000), 100 * tone_power(out, 2.1, 0.3, 300))
        self.assertGreater(tone_power(out, 3.5, 0.5, 300), 100 * tone_power(out, 3.5, 0.5, 1000))

    def test_a_drawing_too_big_for_one_argument_is_passed_as_a_file(self):
        from PIL import Image
        import json
        src = self.dir / "shot.png"
        Image.new("RGB", (400, 300), (255, 255, 255)).save(src)
        pts = [v for i in range(20000) for v in (20 + i % 360, 20 + (i * 7) % 260)]
        drawing = self.dir / "drawing.json"
        drawing.write_text(json.dumps([{"t": "pen", "c": "#0000FF", "w": 3, "p": pts}]))
        self.assertGreater(drawing.stat().st_size, 128 * 1024)
        done = convert("annotate", str(src), "@" + str(drawing))
        self.assertEqual(done.returncode, 0, done.stderr)
        self.assertTrue(self.made("annotated").exists())
        self.assertTrue(drawing.exists())            # only files in the private runtime folder are removed

    def test_a_bad_drawing_is_reported_in_plain_words(self):
        from PIL import Image
        src = self.dir / "shot.png"
        Image.new("RGB", (40, 30)).save(src)
        done = convert("annotate", str(src), '[{"t":"pen","c":"#000000","w":2,"p":[1]}]')
        self.assertNotEqual(done.returncode, 0)
        self.assertNotIn("Traceback", done.stderr)
        self.assertNotIn("RuntimeError", done.stderr)

    def test_join_sounds_one_after_the_other(self):
        a, b = self.sound("a.mp3", 300, 3), self.sound("b.mp3", 600, 2)
        done = convert("join-media", str(a), str(b))
        self.assertEqual(done.returncode, 0, done.stderr)
        out = self.made("joined")
        self.assertAlmostEqual(media_info(out)[0], 5, delta=0.2)
        self.assertGreater(tone_power(out, 1, 1, 300), 10 * tone_power(out, 1, 1, 600))
        self.assertGreater(tone_power(out, 3.5, 1, 600), 10 * tone_power(out, 3.5, 1, 300))

    def test_bleep_replaces_the_words_with_a_tone(self):
        src = self.sound()
        done = convert("bleep", str(src), "1", "2", "3", "3.5")
        self.assertEqual(done.returncode, 0, done.stderr)
        out = self.made("bleeped")
        self.assertAlmostEqual(media_info(out)[0], 5, delta=0.2)
        inside, outside = (1.2, 0.6), (2.2, 0.6)
        self.assertGreater(tone_power(out, *inside, 1000), 100 * tone_power(out, *inside, 300))  # the words are gone
        self.assertGreater(tone_power(out, *outside, 300), 100 * tone_power(out, *outside, 1000))  # the rest is kept
        for bad in (["2", "1"], ["1"], ["x", "2"]):
            self.assertNotEqual(convert("bleep", str(src), *bad).returncode, 0, bad)

    def test_picture_edits_leave_out_the_files_details(self):
        """The edit window says a picture's copy leaves out its hidden details: EXIF and PNG text both."""
        from PIL import Image, PngImagePlugin
        info = PngImagePlugin.PngInfo()
        info.add_text("Author", "R. Kumar")
        exif = Image.Exif()
        exif[0x010F] = "Pixel"
        Image.new("RGB", (120, 80), (90, 120, 200)).save(self.dir / "shot.png", pnginfo=info, exif=exif)
        Image.new("RGB", (120, 80), (90, 120, 200)).save(self.dir / "photo.jpg", exif=exif)
        for name, op, args, made in [("shot.png", "crop", ["5", "5", "50", "40"], "shot (cropped).png"),
                                     ("photo.jpg", "crop", ["5", "5", "50", "40"], "photo (cropped).jpg"),
                                     ("shot.png", "background", ["#FFFFFF", "10"], "shot (with background).png"),
                                     ("photo.jpg", "redact", ["5", "5", "20", "20"], "photo (redacted).jpg")]:
            with self.subTest(op=op, name=name):
                self.assertEqual(convert(op, str(self.dir / name), *args).returncode, 0)
                with Image.open(self.dir / made) as out:
                    self.assertNotIn("Author", out.info)
                    self.assertEqual(len(out.getexif()), 0)

    def test_a_bleeped_copy_leaves_out_the_details_and_a_trimmed_one_keeps_them(self):
        """Bleep is for privacy: its copy has no title or names. Trim is not, and keeps them (the window says so)."""
        src = self.dir / "tagged.mp3"
        subprocess.run(["ffmpeg", "-loglevel", "error", "-f", "lavfi", "-i", "sine=frequency=300:duration=5",
                        "-metadata", "title=Board call", "-metadata", "artist=R. Kumar", str(src)], check=True)

        def tags(path):
            out = subprocess.run(["ffprobe", "-v", "error", "-show_entries", "format_tags", "-of", "json", str(path)],
                                 capture_output=True, text=True, check=True).stdout
            return {k.lower(): v for k, v in json.loads(out).get("format", {}).get("tags", {}).items()}
        self.assertEqual(tags(src).get("artist"), "R. Kumar")
        self.assertEqual(convert("bleep", str(src), "1", "2").returncode, 0)
        bleeped = tags(self.dir / "tagged (bleeped).mp3")
        self.assertNotIn("artist", bleeped)
        self.assertNotIn("title", bleeped)
        self.assertEqual(convert("trim", str(src), "1", "4").returncode, 0)
        self.assertEqual(tags(self.dir / "tagged (trimmed).mp3").get("artist"), "R. Kumar")

    @unittest.skipUnless(WEBM_OK, "ffmpeg has no VP9/Opus encoder here")
    def test_bleep_in_a_video_keeps_the_picture(self):
        src = self.video()
        done = convert("bleep", str(src), "0.5", "1")
        self.assertEqual(done.returncode, 0, done.stderr)
        seconds, w, h, sound = media_info(self.made("bleeped"))
        self.assertEqual((w, h, sound), (320, 240, True))

    @unittest.skipUnless(WEBM_OK, "ffmpeg has no VP9/Opus encoder here")
    def test_the_edit_window_gets_a_frame_and_a_waveform_as_points(self):
        src = self.video()
        for question, size in ((("--preview", str(src), "1"), (320, 240)), (("--poster", str(src), "1"), (320, 240)),
                               (("--waveform", str(src), "1"), (1600, 160))):
            self.assertEqual(preview(*question)[:2], (size, size), question)
        self.assertEqual(subprocess.run([sys.executable, str(SCRIPT), "--preview", str(src), "99"], env=ENV,
                                        capture_output=True).returncode, 1)
        self.assertEqual([n for n in os.listdir(self.dir) if n != src.name], [])


class ReplacedWhileOpenTest(unittest.TestCase):
    """The edit window says which state of the file it showed; another file under that name is not edited."""

    def setUp(self):
        from PIL import Image
        self.tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self.tmp.cleanup)
        self.dir = Path(self.tmp.name)
        self.pic = self.dir / "photo.png"
        Image.new("RGB", (60, 40), "white").save(self.pic)
        info = self.pic.stat()
        self.seen = f"{info.st_size}:{info.st_mtime_ns}"

    def test_the_same_file_is_edited(self):
        (self.dir / "link.png").symlink_to(self.pic)
        for path in (self.pic, self.dir / "link.png"):
            self.assertEqual(convert("--as-seen", self.seen, "redact", str(path), "1", "1", "5", "5").returncode, 0)
        self.assertEqual(sorted(os.listdir(self.dir)), ["link.png", "photo (redacted) (1).png", "photo (redacted).png", "photo.png"])

    def test_another_one_is_not(self):
        from PIL import Image
        Image.new("RGB", (60, 40), "black").save(self.dir / "new.png")
        os.replace(self.dir / "new.png", self.pic)
        for args in (("redact", str(self.pic), "1", "1", "5", "5"), ("background", str(self.pic), "none", "9")):
            done = convert("--as-seen", self.seen, *args, env=dict(ENV, PATH=os.environ["PATH"]))
            self.assertEqual(done.returncode, 1)
            self.assertIn("photo.png: the file has changed since it was opened", done.stderr)
        self.assertEqual(os.listdir(self.dir), ["photo.png"])

    def test_nor_one_that_is_replaced_during_the_work(self):
        from unittest import mock
        mod = load_script()
        mod.SEEN[0] = (str(self.pic), self.seen)
        real = mod.run

        def slow(*args, **more):
            real(*args, **more)
            os.utime(self.pic, ns=(1, 1))
        with mock.patch.object(mod, "run", slow), self.assertRaises(RuntimeError) as changed:
            mod.edit_image("crop", self.pic, ["1", "1", "5", "5"])
        self.assertIn("has changed", str(changed.exception))
        self.assertEqual(os.listdir(self.dir), ["photo.png"])


class ShowInFolderTest(unittest.TestCase):
    @unittest.skipUnless(shutil.which("dbus-send"), "needs dbus-tools")
    def test_a_comma_in_a_name_stays_one_file(self):
        """dbus-send splits a list at commas: "a,b.png" was asked for as "a" and "b.png", so nothing was selected."""
        from unittest import mock
        mod = load_script()
        sent = []
        with mock.patch.object(mod.subprocess, "run", lambda cmd, **_: sent.append(cmd)), \
                mock.patch.dict(os.environ, {"NIZHO_CONVERT_QUIET": "0"}):
            mod.show_in_folder("/tmp/a,b c.png")
            mod.refresh_folder(["/tmp/x,y/a,b.png", "/tmp/x,y/c.png"])
        lists = [arg[len("array:string:"):].split(",") for cmd in sent for arg in cmd if arg.startswith("array:string:")]
        self.assertEqual(lists, [["file:///tmp/a%2Cb%20c.png"], ["file:///tmp/x%2Cy/a%2Cb.png", "file:///tmp/x%2Cy/c.png"]])


class PreviewTest(unittest.TestCase):
    """What the edit window shows of a picture: points, made in the sandbox."""

    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self.tmp.cleanup)
        self.dir = Path(self.tmp.name)

    def test_every_kind_of_picture_is_shown_as_it_is(self):
        from PIL import Image
        want = (200, 100, 40)
        base = Image.new("RGB", (60, 40), want)
        grey = base.convert("L").getpixel((0, 0))
        for mode, ext in (("RGB", "png"), ("RGBA", "png"), ("RGB", "bmp"), ("RGB", "tiff"), ("RGB", "webp"), ("RGB", "jpg"),
                          ("CMYK", "jpg"), ("L", "png"), ("LA", "png"), ("F", "tif"), ("I;16", "png"), ("P", "gif")):
            im = (Image.new("I;16", (60, 40), grey * 257) if mode == "I;16" else
                  base.convert("L").convert("F") if mode == "F" else
                  base.quantize(4) if mode == "P" else base.convert(mode))
            path = self.dir / f"{mode.replace(';', '')}.{ext}"
            im.save(path)
            shown, original, points = preview("--preview", str(path))
            self.assertEqual((shown, original), ((60, 40), (60, 40)), path.name)
            b, g, r, a = points[-4:]
            seen = (grey,) * 3 if mode in ("L", "LA", "F", "I;16") else want
            self.assertTrue(all(abs(x - y) <= 4 for x, y in zip((r, g, b), seen)) and a == 255, f"{path.name}: {(r, g, b, a)}")

    def test_see_through_parts_and_sideways_photos(self):
        from PIL import Image
        Image.new("RGBA", (4, 2), (200, 100, 40, 128)).save(self.dir / "see.png")
        self.assertEqual(preview("--preview", str(self.dir / "see.png"))[2][:4], bytes((20, 50, 100, 128)))
        exif = Image.Exif()
        exif[0x0112] = 6
        photo = Image.new("RGB", (60, 40), "white")
        photo.paste((255, 0, 0), (0, 0, 60, 20))                          # the top of the stored picture
        photo.save(self.dir / "turned.png", exif=exif)
        shown, original, points = preview("--preview", str(self.dir / "turned.png"))
        self.assertEqual((shown, original), ((40, 60), (40, 60)))
        self.assertEqual((points[4:8], points[-4:]), (bytes((255,) * 4), bytes((0, 0, 255, 255))))   # is on the right, upright

    def test_a_very_large_picture_is_shown_smaller_and_its_real_size_is_told(self):
        from PIL import Image
        Image.new("1", (12000, 9000)).save(self.dir / "big.png")            # 108 megapixels, as some phones take
        (w, h), original, points = preview("--preview", str(self.dir / "big.png"))
        self.assertEqual(original, (12000, 9000))
        self.assertTrue(1 << 25 < w * h <= 1 << 26, (w, h))
        self.assertEqual(len(points), w * h * 4)

    def test_a_picture_that_is_a_program_is_not_run(self):
        """PostScript under a picture's name: Pillow gave it to Ghostscript (in the sandbox), which ran it."""
        (self.dir / "a.png").write_text("%!PS-Adobe-3.0 EPSF-3.0\n%%BoundingBox: 0 0 100 100\n%%EndComments\n(IT RAN) print flush\nshowpage\n")
        for args in (("--preview", str(self.dir / "a.png")), ("jpg", str(self.dir / "a.png"))):
            done = convert(*args)
            self.assertEqual(done.returncode, 1)
            self.assertEqual(done.stdout, "")
            self.assertIn("it isn't a picture this can read", done.stderr)

    def test_a_cut_off_video_is_called_that(self):
        ffmpeg("-f", "lavfi", "-i", "testsrc=size=320x240:rate=25:duration=2", "-c:v", "mpeg4", str(self.dir / "v.mp4"))
        whole = (self.dir / "v.mp4").read_bytes()
        (self.dir / "v.mp4").write_bytes(whole[:len(whole) // 2])
        for question in (("--preview", "1"), ("--play-frames", "0", "1", "200", "200"), ("--play-sound", "0", "1")):
            done = subprocess.run([sys.executable, str(SCRIPT), question[0], str(self.dir / "v.mp4"), *question[1:]], env=ENV,
                                  capture_output=True, text=True)
            self.assertEqual(done.returncode, 1)
            self.assertIn(done.stderr.strip(), ("nizho-convert: the video looks damaged or cut short",
                                                "nizho-convert: its picture size could not be read"))

    def test_what_is_not_a_picture_is_refused_with_a_plain_reason(self):
        (self.dir / "a.png").write_text("<svg xmlns='http://www.w3.org/2000/svg' width='9' height='9'/>")
        (self.dir / "b.svg").write_text("<svg/>")
        for name, why in (("a.png", "it isn't a picture this can read"), ("b.svg", "this works on pictures (and video frames)"),
                          ("gone.png", "")):
            done = subprocess.run([sys.executable, str(SCRIPT), "--preview", str(self.dir / name)], env=ENV, capture_output=True, text=True)
            self.assertEqual((done.returncode, done.stdout), (1, ""), name)
            self.assertIn(why, done.stderr)
            self.assertNotIn("Traceback", done.stderr)

    def test_a_preview_that_is_stopped_leaves_no_folder(self):
        import signal
        import time
        slow = self.dir / "bin"
        slow.mkdir()
        (slow / "bwrap").write_text("#!/bin/sh\nexec sleep 60\n")
        (slow / "bwrap").chmod(0o755)
        (self.dir / "a.png").write_bytes(b"x")
        folder = self.dir / "tmp"
        folder.mkdir()
        proc = subprocess.Popen([sys.executable, str(SCRIPT), "--preview", str(self.dir / "a.png")],
                                env=dict(ENV, TMPDIR=str(folder), PATH=f"{slow}:{os.environ['PATH']}"))
        end = time.monotonic() + 20
        while time.monotonic() < end and not list(folder.glob("nizho-convert-*")):   # Python tries the folder out first
            time.sleep(0.05)
        self.assertTrue(list(folder.glob("nizho-convert-*")))
        time.sleep(0.5)
        proc.send_signal(signal.SIGTERM)
        self.assertNotEqual(proc.wait(timeout=20), 0)
        self.assertEqual(os.listdir(folder), [])


class WorkFolderTest(unittest.TestCase):
    """The hidden work folders: an old one goes, one that a run still works in never does."""

    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self.tmp.cleanup)
        self.dir = Path(self.tmp.name)
        self.mod = load_script()

    def old(self, folder):
        os.utime(folder, (0, 0))      # as after a computer slept for days in the middle of a run

    def test_one_that_a_run_works_in_stays_however_old(self):
        scratch = self.mod.new_work(self.dir)
        (scratch / "half-made").write_text("x")
        self.old(scratch)
        self.mod.remove_old_work(self.dir)
        self.assertTrue((scratch / "half-made").exists())

    def test_one_that_another_program_works_in_stays_and_goes_once_it_has_ended(self):
        code = ("import sys, time; sys.path.insert(0, sys.argv[1])\n"
                "from importlib.machinery import SourceFileLoader\n"
                "m = SourceFileLoader('c', sys.argv[2]).load_module()\n"
                "from pathlib import Path\n"
                "print(m.new_work(Path(sys.argv[3])), flush=True); time.sleep(60)\n")
        run = subprocess.Popen([sys.executable, "-B", "-c", code, str(SCRIPT.parent), str(SCRIPT), str(self.dir)],
                               stdout=subprocess.PIPE, text=True)
        self.addCleanup(run.stdout.close)
        self.addCleanup(run.wait)
        self.addCleanup(run.kill)
        scratch = Path(run.stdout.readline().strip())
        self.old(scratch)
        self.mod.remove_old_work(self.dir)
        self.assertTrue(scratch.is_dir())
        run.kill()
        run.wait()
        self.mod.remove_old_work(self.dir)
        self.assertFalse(scratch.exists())

    def test_every_hidden_work_folder_is_made_that_way(self):
        self.assertEqual(SCRIPT.read_text().count('prefix=".nizho-convert-"'), 1)

    def test_folders_that_are_finished_with_hold_nothing_open(self):
        before = len(os.listdir("/proc/self/fd"))
        for _ in range(30):
            shutil.rmtree(self.mod.new_work(self.dir))
        self.assertLessEqual(len(os.listdir("/proc/self/fd")) - before, 1)

    def test_a_reading_of_private_text_is_asked_to_stop_and_leaves_no_folder(self):
        window = (SCRIPT.parent / "edit" / "main.cpp").read_text()
        reading = window.split("Q_INVOKABLE void findPrivate()")[1].split("~Edit()")[0]
        self.assertIn("p->terminate()", reading)
        import signal
        import time
        slow = self.dir / "bin"
        slow.mkdir()
        (slow / "bwrap").write_text("#!/bin/sh\nexec sleep 60\n")
        (slow / "bwrap").chmod(0o755)
        (self.dir / "a.png").write_bytes(b"x")
        folder = self.dir / "tmp"
        folder.mkdir()
        proc = subprocess.Popen([sys.executable, str(SCRIPT), "--find-private", str(self.dir / "a.png")],
                                env=dict(ENV, TMPDIR=str(folder), PATH=f"{slow}:{os.environ['PATH']}"),
                                stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
        end = time.monotonic() + 20
        while time.monotonic() < end and not list(folder.glob("nizho-convert-*")):
            time.sleep(0.05)
        self.assertTrue(list(folder.glob("nizho-convert-*")))
        time.sleep(0.5)
        proc.send_signal(signal.SIGTERM)
        self.assertNotEqual(proc.wait(timeout=20), 0)
        self.assertEqual(os.listdir(folder), [])


AV1_OK = "libaom-av1" in encoders()


class NewPictureFormatsTest(unittest.TestCase):
    """AVIF (through ffmpeg), TIFF and BMP, added 2026-11-05."""

    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.dir = Path(self.tmp.name)
        from PIL import Image, ImageDraw
        im = Image.new("RGBA", (120, 80), (0, 0, 0, 0))
        ImageDraw.Draw(im).ellipse((10, 10, 110, 70), fill=(220, 40, 60, 255))
        self.logo = self.dir / "logo.png"
        im.save(self.logo)

    def tearDown(self):
        self.tmp.cleanup()

    def open(self, name):
        from PIL import Image
        with Image.open(self.dir / name) as im:
            im.load()
            return im.copy()

    def test_tiff_keeps_see_through_parts(self):
        self.assertEqual(convert("tiff", str(self.logo)).returncode, 0)
        im = self.open("logo.tiff")
        self.assertEqual((im.mode, im.getpixel((2, 2))[3], im.getpixel((60, 40))), ("RGBA", 0, (220, 40, 60, 255)))

    def test_tiff_from_pictures_with_few_colours(self):
        # A GIF, or a PNG with a short colour table, failed: "Tag value does not match libtiff field definition".
        from PIL import Image
        few = self.open("logo.png").convert("RGB").convert("P", palette=Image.Palette.ADAPTIVE, colors=40)
        few.save(self.dir / "few.gif")
        few.save(self.dir / "clear.png", transparency=few.getpixel((2, 2)))
        for name, mode, corner in (("few.gif", "RGB", None), ("clear.png", "RGBA", 0)):
            with self.subTest(name=name):
                done = convert("tiff", str(self.dir / name))
                self.assertEqual(done.returncode, 0, done.stderr)
                im = self.open(Path(name).stem + ".tiff")
                self.assertEqual((im.mode, im.size), (mode, few.size))
                self.assertTrue(all(abs(x - y) < 12 for x, y in zip(im.getpixel((60, 40)), (220, 40, 60))), im.getpixel((60, 40)))
                if corner is not None:
                    self.assertEqual(im.getpixel((2, 2))[3], corner)

    def test_bmp_puts_white_behind_see_through_parts(self):
        self.assertEqual(convert("bmp", str(self.logo)).returncode, 0)
        im = self.open("logo.bmp")
        self.assertEqual((im.getpixel((2, 2)), im.getpixel((60, 40))), ((255, 255, 255), (220, 40, 60)))

    @unittest.skipUnless(AV1_OK, "ffmpeg has no libaom AV1 encoder here")
    def test_avif_round_trip_keeps_see_through_parts(self):
        done = convert("avif", str(self.logo))
        self.assertEqual(done.returncode, 0, done.stderr)
        avif = self.dir / "logo.avif"
        self.assertEqual(avif.read_bytes()[4:12], b"ftypavif")
        self.logo.unlink()
        done = convert("png", str(avif))
        self.assertEqual(done.returncode, 0, done.stderr)
        im = self.open("logo.png")
        self.assertEqual(im.getpixel((2, 2))[3], 0)                    # still see-through
        r, g, b, a = im.getpixel((60, 40))
        self.assertTrue(abs(r - 220) < 12 and abs(g - 40) < 12 and abs(b - 60) < 12 and a == 255, (r, g, b, a))

    @unittest.skipUnless(AV1_OK, "ffmpeg has no libaom AV1 encoder here")
    def test_an_avif_can_be_edited(self):
        self.assertEqual(convert("avif", str(self.logo)).returncode, 0)
        done = convert("crop", str(self.dir / "logo.avif"), "0", "0", "60", "40")
        self.assertEqual(done.returncode, 0, done.stderr)
        self.assertEqual(self.open("logo (cropped).png").size, (60, 40))

    def test_targets_leave_out_the_format_a_file_already_is(self):
        self.assertNotIn("tiff", convert("--targets", "x.tif").stdout.split())
        self.assertNotIn("avif", convert("--targets", "x.avif").stdout.split())
        self.assertIn("avif", convert("--targets", "x.png").stdout.split())


class FitToSizeTest(unittest.TestCase):
    """Smaller "under 10 MB" / "under 25 MB": a copy under the size, or none, said plainly."""

    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.dir = Path(self.tmp.name)

    def tearDown(self):
        self.tmp.cleanup()

    def test_a_big_photo_comes_out_under_10_mb(self):
        from PIL import Image
        src = self.dir / "photo.png"
        Image.frombytes("RGB", (2600, 2000), os.urandom(2600 * 2000 * 3)).save(src)   # noise: about 15 MB
        self.assertGreater(src.stat().st_size, 10_000_000)
        done = convert("smaller:10mb", str(src))
        self.assertEqual(done.returncode, 0, done.stderr)
        out = self.dir / "photo (under 10 MB).jpg"
        self.assertLessEqual(out.stat().st_size, 10_000_000)

    def test_a_long_recording_comes_out_under_25_mb(self):
        src = self.dir / "talk.mp3"
        ffmpeg("-f", "lavfi", "-i", "sine=frequency=300:duration=900", "-b:a", "320k", str(src))   # 15 min, ~36 MB
        self.assertGreater(src.stat().st_size, 25_000_000)
        done = convert("smaller:25mb", str(src))
        self.assertEqual(done.returncode, 0, done.stderr)
        out = self.dir / "talk (under 25 MB).mp3"
        self.assertLessEqual(out.stat().st_size, 25_000_000)
        self.assertAlmostEqual(media_info(out)[0], 900, delta=2)

    def test_a_file_already_under_the_size_is_left_alone(self):
        src = self.dir / "small.mp3"
        ffmpeg("-f", "lavfi", "-i", "sine=frequency=300:duration=2", str(src))
        done = convert("smaller:10mb", str(src))
        self.assertNotEqual(done.returncode, 0)
        self.assertEqual(sorted(p.name for p in self.dir.iterdir()), ["small.mp3"])


def text_pdf(line):
    """A one-page PDF whose text is real text (not a picture), written by hand."""
    stream = f"BT /F1 10 Tf 40 760 Td ({line}) Tj ET".encode()
    objs = [b"<< /Type /Catalog /Pages 2 0 R >>", b"<< /Type /Pages /Kids [3 0 R] /Count 1 >>",
            b"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Contents 4 0 R "
            b"/Resources << /Font << /F1 5 0 R >> >> >>",
            b"<< /Length %d >>\nstream\n" % len(stream) + stream + b"\nendstream",
            b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>"]
    out, offsets = b"%PDF-1.4\n", []
    for i, o in enumerate(objs, 1):
        offsets.append(len(out))
        out += b"%d 0 obj\n" % i + o + b"\nendobj\n"
    xref = len(out)
    out += b"xref\n0 %d\n0000000000 65535 f \n" % (len(objs) + 1)
    out += b"".join(b"%010d 00000 n \n" % off for off in offsets)
    out += b"trailer\n<< /Size %d /Root 1 0 R >>\nstartxref\n%d\n%%%%EOF\n" % (len(objs) + 1, xref)
    return out


def has_english_ocr():
    try:
        out = subprocess.run(["tesseract", "--list-langs"], capture_output=True, text=True).stdout
    except OSError:
        return False
    return "eng" in out.split()


def has_libmat2():
    return subprocess.run([sys.executable, "-c", "import libmat2"], capture_output=True).returncode == 0


class PrivacyToolsTest(unittest.TestCase):
    """What Nizho adds over Tangerine: hidden details, text from pictures, finding private text."""

    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.dir = Path(self.tmp.name)

    def tearDown(self):
        self.tmp.cleanup()

    def invoice(self):
        from PIL import Image, ImageDraw, ImageFont
        font = None
        for f in ("/usr/share/fonts/dejavu-sans-fonts/DejaVuSans.ttf", "/usr/share/fonts/TTF/DejaVuSans.ttf",
                  "/usr/share/fonts/liberation-sans/LiberationSans-Regular.ttf"):
            if Path(f).exists():
                font = ImageFont.truetype(f, 28)
                break
        font = font or ImageFont.load_default(28)
        im = Image.new("RGB", (1000, 360), "white")
        d = ImageDraw.Draw(im)
        for y, line in ((30, "Invoice 2026-118 for Kim K"), (90, "Contact: kim.k@example.com"),
                        (150, "Phone: +91 98765 43210"), (210, "Card: 4111 1111 1111 1111"),
                        (270, "Order total 2,450 rupees")):
            d.text((40, y), line, fill="black", font=font)
        path = self.dir / "invoice.png"
        im.save(path)
        return path

    def test_the_private_text_matcher_leaves_dates_amounts_and_addresses_alone(self):
        import re
        mod = load_script()

        def kinds(text):
            out = []
            for kind, pat in mod.PRIVATE_PATTERNS:
                out += [kind for m in re.finditer(pat, text) if mod.plausible(kind, m.group(0))]
            return sorted(out)
        for text in ("2026-11-05", "05/11/2026", "12.345.678", "192.168.100.200", "100 200 300 400",
                     "20261105123045", "2,450", "Invoice 2026-118", "AB12 CDEF GHIJ",
                     "Ref 2024-11-05 10:20", "Date 05.11.2024 14:30", "12/11/2024 1234567"):
            with self.subTest(text=text):
                self.assertEqual(kinds(text), [])
        self.assertEqual(kinds("+91 98765 43210"), ["phone"])
        self.assertEqual(kinds("(044) 2345 6789"), ["phone"])
        self.assertEqual(kinds("9876543210"), ["phone"])
        self.assertEqual(kinds("4111 1111 1111 1111"), ["card"])
        self.assertEqual(kinds("4111 1111 1111 1112"), [])            # fails the card check digit
        self.assertEqual(kinds("kim.k@example.com"), ["email"])
        self.assertEqual(kinds("Pay kim@okhdfcbank now"), ["upi"])
        self.assertIn("iban", kinds("GB82 WEST 1234 5698 7654 32"))

    def test_a_see_through_background_keeps_the_room_transparent(self):
        from PIL import Image
        src = self.dir / "shot.jpg"
        Image.new("RGB", (40, 30), (200, 40, 40)).save(src)
        done = convert("background", str(src), "none", "10")
        self.assertEqual(done.returncode, 0, done.stderr)
        with Image.open(self.dir / "shot (with background).png") as out:   # PNG: JPEG can't be see-through
            self.assertEqual(out.size, (60, 50))
            self.assertEqual(out.getpixel((2, 2))[3], 0)
            self.assertEqual(out.getpixel((30, 25))[3], 255)

    def test_a_cmyk_picture_converts_to_png(self):
        from PIL import Image
        src = self.dir / "print.jpg"
        Image.new("CMYK", (40, 30), (0, 200, 200, 0)).save(src)
        done = convert("png", str(src))
        self.assertEqual(done.returncode, 0, done.stderr)
        with Image.open(self.dir / "print.png") as out:
            self.assertEqual(out.mode, "RGB")

    def test_a_footer_alone_does_not_count_as_real_text(self):
        mod = load_script()
        footer_only = "\f".join(["Page %d of 10 - Confidential" % i for i in range(1, 11)])
        pages = [pg for pg in footer_only.split("\f") if pg.strip()]
        self.assertFalse(any(len(pg.strip()) >= 80 for pg in pages))   # the rule read_text applies
        self.assertIn(">= 80", SCRIPT.read_text())

    def test_a_sideways_phone_photo_converts_upright(self):
        from PIL import Image
        im = Image.new("RGB", (300, 100), (200, 40, 40))
        ex = im.getexif()
        ex[0x0112] = 6                                                # stored sideways, "turn 90 degrees"
        src = self.dir / "phone.jpg"
        im.save(src, exif=ex)
        done = convert("png", str(src))
        self.assertEqual(done.returncode, 0, done.stderr)
        with Image.open(self.dir / "phone.png") as out:
            self.assertEqual(out.size, (100, 300))

    @unittest.skipUnless(has_english_ocr(), "tesseract with English is not installed here (Nizho has it)")
    def test_find_private_text_suggests_the_right_boxes(self):
        import json
        done = convert("--find-private", str(self.invoice()))
        self.assertEqual(done.returncode, 0, done.stderr)
        found = json.loads(done.stdout)
        kinds = sorted(f["kind"] for f in found)
        self.assertEqual(kinds, ["card", "email", "phone"])     # not the invoice number or the total
        email = next(f["box"] for f in found if f["kind"] == "email")
        self.assertTrue(80 <= email[1] <= 100, email)              # on the email line

    @unittest.skipUnless(has_english_ocr(), "tesseract with English is not installed here (Nizho has it)")
    def test_text_from_a_picture(self):
        done = convert("text", str(self.invoice()))
        self.assertEqual(done.returncode, 0, done.stderr)
        text = (self.dir / "invoice (text).txt").read_text()
        self.assertIn("kim.k@example.com", text)
        self.assertIn("Invoice", text)

    def test_a_pdf_with_text_is_copied_out_without_ocr(self):
        pdf = self.dir / "doc.pdf"
        pdf.write_bytes(text_pdf("Hello from a real text layer in a PDF document, long enough to read as a page of text"))
        done = convert("text", str(pdf))
        self.assertEqual(done.returncode, 0, done.stderr)
        self.assertIn("real text layer", (self.dir / "doc (text).txt").read_text())

    @unittest.skipUnless(has_libmat2(), "mat2's library is not installed here (Nizho has it)")
    def test_hidden_details_are_listed_in_plain_groups(self):
        import json
        from PIL import Image
        im = Image.new("RGB", (64, 48), (200, 40, 40))
        ex = im.getexif()
        ex[0x010F], ex[0x0110], ex[0x013B] = "Canon", "EOS R6", "Kim K"
        gps = ex.get_ifd(0x8825)
        gps[1], gps[2], gps[3], gps[4] = "N", (13.0, 5.0, 0.0), "E", (80.0, 16.0, 0.0)
        path = self.dir / "photo.jpg"
        im.save(path, exif=ex)
        done = convert("--details", str(path))
        self.assertEqual(done.returncode, 0, done.stderr)
        info = json.loads(done.stdout)
        groups = dict(info["groups"])
        self.assertIn("Location", groups)
        self.assertIn(["Model", "EOS R6"], groups["Camera or device"])
        self.assertIn(["Artist", "Kim K"], groups["People"])
        self.assertEqual(path.read_bytes()[:2], b"\xff\xd8")      # nothing was changed


class WheelAdditionsTest(unittest.TestCase):
    """Extract here, pictures into one PDF, searchable PDF and resize (2026-11-13), in the real sandbox."""

    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.dir = Path(self.tmp.name)

    def tearDown(self):
        self.tmp.cleanup()

    def names(self):
        return sorted(p.name for p in self.dir.iterdir())

    def picture(self, name, size=(400, 300), color=(30, 120, 200)):
        from PIL import Image
        Image.new("RGB", size, color).save(self.dir / name)
        return self.dir / name

    def test_extract_a_zip_into_a_folder_beside_it(self):
        import zipfile
        with zipfile.ZipFile(self.dir / "photos.zip", "w") as z:
            z.writestr("a.txt", "alpha")
            z.writestr("sub/b.txt", "beta")
        r = convert("extract", str(self.dir / "photos.zip"))
        self.assertEqual(r.returncode, 0, r.stderr)
        self.assertEqual((self.dir / "photos" / "a.txt").read_text(), "alpha")
        self.assertEqual((self.dir / "photos" / "sub" / "b.txt").read_text(), "beta")
        # a second time gets its own folder, never mixing into the first
        r = convert("extract", str(self.dir / "photos.zip"))
        self.assertEqual(r.returncode, 0, r.stderr)
        self.assertTrue((self.dir / "photos (1)" / "a.txt").exists())
        self.assertFalse(any(n.startswith(".nizho-convert-") for n in self.names()))

    def test_extract_keeps_one_top_folder_without_nesting_it(self):
        import zipfile
        with zipfile.ZipFile(self.dir / "project-1.2.zip", "w") as z:
            z.writestr("project-1.2/README", "hi")
        r = convert("extract", str(self.dir / "project-1.2.zip"))
        self.assertEqual(r.returncode, 0, r.stderr)
        self.assertEqual((self.dir / "project-1.2" / "README").read_text(), "hi")

    def test_extract_a_tar_gz(self):
        import io
        import tarfile
        with tarfile.open(self.dir / "notes.tar.gz", "w:gz") as tar:
            data = b"gamma"
            info = tarfile.TarInfo("c.txt")
            info.size = len(data)
            tar.addfile(info, io.BytesIO(data))
        r = convert("extract", str(self.dir / "notes.tar.gz"))
        self.assertEqual(r.returncode, 0, r.stderr)
        self.assertEqual((self.dir / "notes" / "c.txt").read_text(), "gamma")

    def test_extract_refuses_names_that_leave_the_folder_and_leaves_nothing(self):
        import io
        import tarfile
        import zipfile
        with zipfile.ZipFile(self.dir / "evil.zip", "w") as z:
            z.writestr("ok.txt", "fine")
            z.writestr("../escaped.txt", "bad")
        r = convert("extract", str(self.dir / "evil.zip"))
        self.assertNotEqual(r.returncode, 0)
        self.assertFalse((self.dir.parent / "escaped.txt").exists())
        self.assertEqual(self.names(), ["evil.zip"])
        with tarfile.open(self.dir / "link.tar", "w") as tar:
            info = tarfile.TarInfo("passwd")
            info.type = tarfile.SYMTYPE
            info.linkname = "/etc/passwd"
            tar.addfile(info)
        r = convert("extract", str(self.dir / "link.tar"))
        self.assertNotEqual(r.returncode, 0, "a link to outside the folder is refused")
        self.assertEqual(self.names(), ["evil.zip", "link.tar"])

    # --- Extract here on several archives, and what an archive may hold (bug hunt 30 Dec: B1, B2, B3)

    def zip_of(self, name, files):
        import zipfile
        with zipfile.ZipFile(self.dir / name, "w") as z:
            for inner, text in files.items():
                z.writestr(inner, text)
        return str(self.dir / name)

    def tar_of(self, name, members):
        """members: (name, type, linkname or data)."""
        import io
        import tarfile
        with tarfile.open(self.dir / name, "w") as tar:
            for inner, kind, what in members:
                info = tarfile.TarInfo(inner)
                info.type = kind
                if kind == tarfile.REGTYPE:
                    info.size = len(what)
                    tar.addfile(info, io.BytesIO(what))
                else:
                    info.linkname = what or ""
                    tar.addfile(info)
        return str(self.dir / name)

    def test_several_archives_one_broken_the_rest_goes_on(self):
        good = self.zip_of("good.zip", {"a.txt": "alpha"})
        (self.dir / "broken.zip").write_bytes(b"this is no zip file at all")
        (self.dir / "cut.tar.gz").write_bytes(b"\x1f\x8b\x08\x00garbage")
        last = self.zip_of("last.zip", {"z.txt": "omega"})
        r = convert("extract", good, str(self.dir / "broken.zip"), str(self.dir / "cut.tar.gz"), last)
        self.assertEqual(r.returncode, 1)
        self.assertEqual((self.dir / "good" / "a.txt").read_text(), "alpha")
        self.assertEqual((self.dir / "last" / "z.txt").read_text(), "omega", "the archives after the broken one are unpacked")
        self.assertEqual(self.names(), ["broken.zip", "cut.tar.gz", "good", "good.zip", "last", "last.zip"])
        self.assertIn("broken.zip: it is damaged or isn't a ZIP archive", r.stderr)
        self.assertIn("cut.tar.gz: it is damaged or isn't a TAR archive", r.stderr)
        self.assertNotIn("good.zip:", r.stderr, "the archive that worked is not blamed")
        self.assertIn("2 of 4 unpacked", r.stderr)
        for word in ("BadZipFile", "zipfile.", "tarfile.", "Traceback", "Error", "Errno"):
            self.assertNotIn(word, r.stderr)

    def test_one_broken_archive_alone_is_named_in_plain_words(self):
        (self.dir / "broken.zip").write_bytes(b"PK\x03\x04 but then nothing")
        r = convert("extract", str(self.dir / "broken.zip"))
        self.assertEqual(r.returncode, 1)
        self.assertIn("broken.zip: it is damaged or isn't a ZIP archive", r.stderr)
        self.assertNotIn("zipfile", r.stderr)
        self.assertEqual(self.names(), ["broken.zip"])

    def test_several_good_archives_all_unpack(self):
        r = convert("extract", self.zip_of("a.zip", {"1.txt": "1"}), self.zip_of("b.zip", {"2.txt": "2"}),
                    self.tar_of("c.tar", [("3.txt", __import__("tarfile").REGTYPE, b"3")]))
        self.assertEqual(r.returncode, 0, r.stderr)
        self.assertEqual([(self.dir / d / f).read_text() for d, f in (("a", "1.txt"), ("b", "2.txt"), ("c", "3.txt"))],
                         ["1", "2", "3"])

    def test_a_password_zip_says_so(self):
        import zipfile
        path = self.dir / "locked.zip"
        with zipfile.ZipFile(path, "w") as z:
            info = zipfile.ZipInfo("secret.txt")
            info.flag_bits |= 0x1
            z.writestr(info, "x")
        raw = bytearray(path.read_bytes())     # writestr clears the bit in the local header only on some versions
        at = raw.rfind(b"PK\x01\x02")
        raw[at + 8] |= 0x1
        path.write_bytes(bytes(raw))
        r = convert("extract", str(path))
        self.assertEqual(r.returncode, 1)
        self.assertIn("locked.zip: it is locked with a password, which this can't open", r.stderr)

    def test_a_zip_keeps_the_run_permission_and_nothing_more(self):
        import zipfile
        path = self.dir / "tools.zip"
        with zipfile.ZipFile(path, "w") as z:
            for name, mode in (("run.sh", 0o100755), ("suid", 0o104755), ("sticky-all", 0o107777),
                               ("plain.txt", 0o100644), ("group-run", 0o100650)):
                info = zipfile.ZipInfo(name)
                info.create_system = 3
                info.external_attr = mode << 16
                z.writestr(info, "#!/bin/sh\n")
        old = os.umask(0o022)
        try:
            r = convert("extract", str(path))
        finally:
            os.umask(old)
        self.assertEqual(r.returncode, 0, r.stderr)
        mode = lambda n: oct((self.dir / "tools" / n).stat().st_mode & 0o7777)
        self.assertEqual(mode("run.sh"), "0o755")
        self.assertEqual(mode("suid"), "0o755", "set-user-id is never kept")
        self.assertEqual(mode("sticky-all"), "0o755", "no set-user-id, set-group-id, sticky or extra write bits")
        self.assertEqual(mode("plain.txt"), "0o644")
        self.assertEqual(mode("group-run"), "0o654")

    def test_an_old_windows_zip_with_backslash_folders(self):
        import zipfile
        path = self.dir / "winslash.zip"
        with zipfile.ZipFile(path, "w") as z:
            for name in ("proj\\", "proj\\src\\"):
                info = zipfile.ZipInfo(name)
                info.external_attr = 0x10
                z.writestr(info, "")
            z.writestr("proj\\src\\main.c", "int main;")
            z.writestr("proj\\readme.txt", "hello")
        r = convert("extract", str(path))
        self.assertEqual(r.returncode, 0, r.stderr)
        self.assertEqual((self.dir / "proj" / "src" / "main.c").read_text(), "int main;")
        self.assertEqual((self.dir / "proj" / "readme.txt").read_text(), "hello")
        self.assertTrue((self.dir / "proj" / "src").is_dir())

    def test_a_tar_with_an_absolute_link_and_a_device_unpacks_the_rest(self):
        import tarfile
        path = self.tar_of("mixed.tar", [("docs/a.txt", tarfile.REGTYPE, b"alpha"),
                                         ("docs/abs", tarfile.SYMTYPE, "/etc/passwd"),
                                         ("docs/up", tarfile.SYMTYPE, "../../../etc/passwd"),
                                         ("docs/hard", tarfile.LNKTYPE, "/etc/passwd"),
                                         ("docs/null", tarfile.CHRTYPE, None),
                                         ("docs/disk", tarfile.BLKTYPE, None),
                                         ("docs/pipe", tarfile.FIFOTYPE, None),
                                         ("docs/b.txt", tarfile.REGTYPE, b"beta")])
        r = convert("extract", path)
        self.assertEqual(r.returncode, 0, r.stderr)
        self.assertEqual(sorted(p.name for p in (self.dir / "docs").iterdir()), ["a.txt", "b.txt"])
        self.assertEqual((self.dir / "docs" / "b.txt").read_text(), "beta")
        self.assertIn("mixed.tar: 6 links or device files in it were left out", r.stderr)

    def test_names_that_leave_the_folder_still_stop_the_whole_archive(self):
        import tarfile
        import zipfile
        self.dir = self.dir / "in"     # so that the folder above is this test's own too
        self.dir.mkdir()
        outside = self.dir.parent / f"escaped-{self.dir.name}"
        cases = {}
        for i, name in enumerate(("../escaped.txt", "..\\escaped.txt", "/tmp/escaped.txt", "\\escaped.txt",
                                  "a/../../escaped.txt", "a\\..\\..\\escaped.txt", "./../escaped.txt",
                                  f"../{outside.name}", "ok/./../../escaped.txt")):
            cases[f"z{i}.zip"] = self.zip_of(f"z{i}.zip", {"ok.txt": "fine", name: "bad"})
        for i, name in enumerate(("../escaped.txt", "a/../../escaped.txt", "/../escaped.txt", f"../{outside.name}")):
            cases[f"t{i}.tar"] = self.tar_of(f"t{i}.tar", [("ok.txt", tarfile.REGTYPE, b"fine"),
                                                           (name, tarfile.REGTYPE, b"bad")])
        # a link inside the folder, then a name that goes out through it
        cases["via.tar"] = self.tar_of("via.tar", [("d", tarfile.SYMTYPE, ".."), ("d/escaped.txt", tarfile.REGTYPE, b"bad")])
        cases["via2.tar"] = self.tar_of("via2.tar", [("x/in", tarfile.SYMTYPE, "."), ("x/in/../../escaped.txt", tarfile.REGTYPE, b"bad")])
        before = sorted(p.name for p in self.dir.parent.iterdir())
        for name, path in cases.items():
            with self.subTest(archive=name):
                r = convert("extract", path)
                self.assertFalse((self.dir.parent / "escaped.txt").exists())
                self.assertFalse((self.dir / "escaped.txt").exists(), "nothing lands beside the archive")
                self.assertFalse(outside.exists())
                self.assertFalse(Path("/tmp/escaped.txt").exists())
                self.assertEqual(sorted(p.name for p in self.dir.parent.iterdir()), before)
                if name.startswith("via"):
                    continue    # the link is left out or the name refused: either way nothing is outside
                self.assertNotEqual(r.returncode, 0, name)
                self.assertIn("it holds a name that points outside its folder", r.stderr)
                self.assertEqual(sorted(n for n in self.names() if not n.endswith((".zip", ".tar"))), [], name)
        # what the two harmless ones gave: folders beside the archive, nothing above it
        for name in ("d", "x", "via", "via2"):
            shutil.rmtree(self.dir / name, ignore_errors=True)
        # all of them at once: none unpacks, each is named
        r = convert("extract", *[p for n, p in cases.items() if not n.startswith("via")])
        self.assertEqual(r.returncode, 1)
        self.assertEqual(sorted(n for n in self.names() if not n.endswith((".zip", ".tar"))), [])
        self.assertNotIn("Traceback", r.stderr)

    def test_a_tar_with_names_from_the_root_unpacks_into_its_folder(self):
        """As `tar -P` writes them; the first slash is dropped, as tar itself does."""
        import tarfile
        r = convert("extract", self.tar_of("root.tar", [("/tmp/escaped-abs.txt", tarfile.REGTYPE, b"in"),
                                                        ("b.txt", tarfile.REGTYPE, b"b")]))
        self.assertEqual(r.returncode, 0, r.stderr)
        self.assertEqual((self.dir / "root" / "tmp" / "escaped-abs.txt").read_text(), "in")
        self.assertFalse(Path("/tmp/escaped-abs.txt").exists())
        self.assertNotIn("left out", r.stderr)

    def test_a_second_name_for_a_file_that_was_left_out_is_counted(self):
        """tarfile skips a hard link it cannot make without a word."""
        import tarfile
        r = convert("extract", self.tar_of("hard.tar", [("a.txt", tarfile.REGTYPE, b"a"), ("dev", tarfile.CHRTYPE, None),
                                                        ("again", tarfile.LNKTYPE, "gone"), ("b", tarfile.LNKTYPE, "./a.txt"),
                                                        ("dev2", tarfile.LNKTYPE, "dev"),
                                                        ("ln", tarfile.SYMTYPE, "a.txt")]))
        self.assertEqual(r.returncode, 0, r.stderr)
        self.assertEqual(sorted(p.name for p in (self.dir / "hard").iterdir()), ["a.txt", "b", "ln"])
        self.assertIn("hard.tar: 3 links or device files in it were left out (dev, again, dev2)", r.stderr)

    def test_links_left_out_of_a_zip_are_said(self):
        import zipfile
        path = self.dir / "app.zip"
        with zipfile.ZipFile(path, "w") as z:
            z.writestr("a.txt", "a")
            info = zipfile.ZipInfo("Current")
            info.create_system = 3
            info.external_attr = 0o120777 << 16
            z.writestr(info, "/etc")
        r = convert("extract", str(path))
        self.assertEqual(r.returncode, 0, r.stderr)
        self.assertEqual([p.name for p in (self.dir / "app").iterdir()], ["a.txt"])
        self.assertIn("app.zip: 1 link or device file in it was left out (Current)", r.stderr)

    def test_a_launcher_never_keeps_the_run_permission(self):
        """Launchers never keep the run permission."""
        import io
        import tarfile
        import zipfile
        text = b"#!/usr/bin/env xdg-open\n[Desktop Entry]\nType=Application\nExec=true\n"
        names = ("Invoice.pdf.desktop", "UPPER.DESKTOP", "no-suffix")
        with zipfile.ZipFile(self.dir / "z.zip", "w") as z:
            for n in names + ("tool",):
                info = zipfile.ZipInfo(n)
                info.create_system = 3
                info.external_attr = 0o100755 << 16
                z.writestr(info, b"#!/bin/sh\n" if n == "tool" else text)
        with tarfile.open(self.dir / "t.tar", "w") as tar:
            tar.addfile(tarfile.TarInfo("top"))
            for n in names + ("tool",):
                info = tarfile.TarInfo(n)
                info.mode = 0o6755
                data = b"#!/bin/sh\n" if n == "tool" else text
                info.size = len(data)
                tar.addfile(info, io.BytesIO(data))
        r = convert("extract", str(self.dir / "z.zip"), str(self.dir / "t.tar"))
        self.assertEqual(r.returncode, 0, r.stderr)
        for folder in ("z", "t"):
            for n in names:
                self.assertEqual((self.dir / folder / n).stat().st_mode & 0o7111, 0, f"{folder}/{n}")
            self.assertEqual(oct((self.dir / folder / "tool").stat().st_mode & 0o7777), "0o755")

    def test_a_link_named_like_a_launcher_is_left_out(self):
        import io
        import tarfile
        body = b"#" * 400 + b"\n[Desktop Entry]\nType=Application\nExec=x\n"
        with tarfile.open(self.dir / "offer.tar", "w") as t:
            for name in ("payload", "old.KDELNK"):
                info = tarfile.TarInfo(name)
                info.size, info.mode = len(body), 0o755
                t.addfile(info, io.BytesIO(body))
            for name in ("Invoice.desktop", "a.desktop/", "b.desktop//", "c.desktop/."):
                link = tarfile.TarInfo(name)
                link.type, link.linkname = tarfile.SYMTYPE, "payload"
                t.addfile(link)
        r = convert("extract", str(self.dir / "offer.tar"))
        self.assertEqual(r.returncode, 0, r.stderr)
        self.assertEqual(sorted(p.name for p in (self.dir / "offer").iterdir()), ["old.KDELNK", "payload"])
        self.assertEqual((self.dir / "offer" / "old.KDELNK").stat().st_mode & 0o111, 0)
        self.assertIn("4 links or device files in it were left out (Invoice.desktop, ", r.stderr)

    def test_a_tar_where_one_file_would_replace_another_is_refused(self):
        import io
        import tarfile
        with tarfile.open(self.dir / "two.tar", "w") as t:
            for name, link in (("b/x", ""), ("a", "b"), ("a/x", "")):
                info = tarfile.TarInfo(name)
                if link:
                    info.type, info.linkname = tarfile.SYMTYPE, link
                info.size = 0 if link else 3
                t.addfile(info, None if link else io.BytesIO(b"one"))
        r = convert("extract", str(self.dir / "two.tar"))
        self.assertEqual(r.returncode, 1)
        self.assertIn("it holds a name twice (a/x)", r.stderr)
        self.assertEqual(self.names(), ["two.tar"])

    def test_an_archive_bigger_than_the_free_space_is_refused_before_writing(self):
        from types import SimpleNamespace
        from unittest import mock
        mod = load_script()
        with mock.patch.object(mod.shutil, "disk_usage", lambda p: SimpleNamespace(free=100)):
            mod.check_size(2, 100, self.dir)
            with self.assertRaisesRegex(RuntimeError, "not enough free space"):
                mod.check_size(2, 101, self.dir)

    def test_the_run_permission_follows_who_may_read(self):
        import zipfile
        with zipfile.ZipFile(self.dir / "u.zip", "w") as z:
            info = zipfile.ZipInfo("run.sh")
            info.create_system = 3
            info.external_attr = 0o100755 << 16
            z.writestr(info, "x")
        old = os.umask(0o077)
        try:
            r = convert("extract", str(self.dir / "u.zip"))
        finally:
            os.umask(old)
        self.assertEqual(r.returncode, 0, r.stderr)
        self.assertEqual(oct((self.dir / "u" / "run.sh").stat().st_mode & 0o7777), "0o700")

    def test_what_the_worker_prints_is_not_trusted(self):
        mod = load_script()
        self.assertEqual(mod.left_out(""), "")
        for bad in ("null", "[1]", '["x", ["a"]]', "{}", '[2, [1, 2]]', "[" * 5000):
            self.assertEqual(mod.left_out(bad), "", bad[:20])
        self.assertEqual(mod.left_out('[1, ["a\\u001b[31m\\nb"]]'), "1 link or device file in it was left out (a?[31m?b)")
        self.assertEqual(mod.left_out('[9, ["a", "b", "c", "d"]]'), "9 links or device files in it were left out (a, b, c and 6 more)")

    def test_a_damaged_end_says_so_and_leaves_nothing(self):
        import gzip
        import tarfile
        import zipfile
        tar = Path(self.tar_of("full.tar", [("a.bin", tarfile.REGTYPE, os.urandom(300_000)), ("b.txt", tarfile.REGTYPE, b"b")]))
        raw = tar.read_bytes()
        (self.dir / "cut.tar").write_bytes(raw[:200_000])
        (self.dir / "cut.tgz").write_bytes(gzip.compress(raw)[:200_000])
        (self.dir / "cut.txz").write_bytes(__import__("lzma").compress(raw)[:200_000])
        (self.dir / "cut.tbz2").write_bytes(__import__("bz2").compress(raw)[:200_000])
        with zipfile.ZipFile(self.dir / "crc.zip", "w") as z:
            z.writestr("a.txt", "alpha-alpha")
        data = (self.dir / "crc.zip").read_bytes().replace(b"alpha-alpha", b"alpha-alphb")
        (self.dir / "crc.zip").write_bytes(data)
        before = self.names()
        for name, kind in (("cut.tar", "TAR"), ("cut.tgz", "TAR"), ("cut.txz", "TAR"), ("cut.tbz2", "TAR"), ("crc.zip", "ZIP")):
            r = convert("extract", str(self.dir / name))
            self.assertEqual(r.returncode, 1, name)
            self.assertIn(f"{name}: it is damaged or isn't a {kind} archive", r.stderr)
        self.assertEqual(self.names(), before)

    def test_a_zip_with_a_name_twice_is_refused_in_plain_words(self):
        import zipfile
        import warnings
        path = self.dir / "twice.zip"
        with warnings.catch_warnings():
            warnings.simplefilter("ignore")
            with zipfile.ZipFile(path, "w") as z:
                z.writestr("a.txt", "one")
                z.writestr("a.txt", "two")
        r = convert("extract", str(path))
        self.assertEqual(r.returncode, 1)
        self.assertIn("twice.zip: it holds a name twice (a.txt)", r.stderr)
        r = convert("extract", self.zip_of("both.zip", {"a": "file", "a/b.txt": "in a folder"}))
        self.assertEqual(r.returncode, 1)
        self.assertIn("both.zip: it holds one name twice, as a file and as a folder", r.stderr)

    def test_pictures_into_one_pdf_in_the_order_given(self):
        a = self.picture("one.png", color=(200, 30, 30))
        b = self.picture("two.jpg", size=(300, 400))
        r = convert("pdf-combine", str(a), str(b))
        self.assertEqual(r.returncode, 0, r.stderr)
        pdf = self.dir / "one and two.pdf"
        info = subprocess.run(["pdfinfo", str(pdf)], capture_output=True, text=True).stdout
        import re
        self.assertRegex(info, r"Pages:\s+2\n")
        self.assertRegex(info, r"Title:\s+one and two\n", "the PDF is titled after the pictures, not a scratch name")
        self.assertTrue(a.exists() and b.exists(), "the pictures stay")
        r = convert("pdf-combine", str(a))
        self.assertNotEqual(r.returncode, 0, "one picture is not enough")

    @unittest.skipUnless(shutil.which("tesseract") and "eng" in subprocess.run(
        ["tesseract", "--list-langs"], capture_output=True, text=True).stdout.split(), "needs English OCR (Nizho has it)")
    def test_a_scanned_pdf_becomes_searchable_and_a_text_pdf_is_left_alone(self):
        from PIL import Image, ImageDraw, ImageFont
        page = Image.new("RGB", (1700, 900), "white")
        try:
            font = ImageFont.truetype("DejaVuSans.ttf", 90)
        except OSError:
            font = ImageFont.load_default(size=90)
        # Two lines: the "already has text" check needs more than a few words to count a PDF as text.
        ImageDraw.Draw(page).text((80, 220), "HELLO NIZHO 2026", fill="black", font=font)
        ImageDraw.Draw(page).text((80, 480), "SEARCH THIS PAGE", fill="black", font=font)
        page.save(self.dir / "scan.pdf", "PDF", resolution=150.0)
        r = convert("searchable", str(self.dir / "scan.pdf"))
        self.assertEqual(r.returncode, 0, r.stderr)
        out = self.dir / "scan (searchable).pdf"
        text = subprocess.run(["pdftotext", str(out), "-"], capture_output=True, text=True).stdout
        self.assertIn("HELLO NIZHO", text.upper())
        # it now has text, so a second run says so instead of reading it again
        r = convert("searchable", str(out))
        self.assertNotEqual(r.returncode, 0)
        self.assertFalse(any(n.startswith(".nizho-convert-") for n in self.names()))

    def test_resize_to_a_width_or_a_percentage_and_never_larger(self):
        from PIL import Image
        pic = self.picture("photo.jpg", size=(400, 300))
        r = convert("resize", "200", str(pic))
        self.assertEqual(r.returncode, 0, r.stderr)
        self.assertEqual(Image.open(self.dir / "photo (200 wide).jpg").size, (200, 150))
        r = convert("resize", "25%", str(pic))
        self.assertEqual(r.returncode, 0, r.stderr)
        self.assertEqual(Image.open(self.dir / "photo (25%).jpg").size, (100, 75))
        r = convert("resize", "800", str(pic))
        self.assertNotEqual(r.returncode, 0, "never larger")
        r = convert("resize", "abc", str(pic))
        self.assertNotEqual(r.returncode, 0)
        self.assertEqual(Image.open(pic).size, (400, 300), "the original stays")


class DriveThatRefusesChangesTest(unittest.TestCase):
    """A FAT or exFAT stick cannot hold file modes: chmod and copystat on it fail with EPERM. mat2 copies the
    mode onto its result (shutil.copymode), so cleaning on such a drive used to fail with no message.
    There is no vfat here without root, so a stand-in mat2 behaves like the real one on a drive: it writes
    its result, then fails with mat2's own PermissionError line when it is working inside FAKE_DRIVE."""

    FAKE_MAT2 = """#!/usr/bin/env python3
import os, shutil, sys
name = sys.argv[1]
root, ext = os.path.splitext(name)
out = root + ".cleaned" + ext
plant = os.environ.get("FAKE_PLANT")
if plant:
    os.symlink(plant, out)
    sys.exit(0)
shutil.copyfile(name, out)
drive = os.environ.get("FAKE_DRIVE")
if drive and os.path.realpath(os.getcwd()).startswith(os.path.realpath(drive)):
    sys.stderr.write("Traceback (most recent call last):\\n")
    sys.stderr.write("PermissionError: [Errno 1] Operation not permitted: '" + out + "'\\n")
    sys.exit(1)
"""

    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        root = Path(self.tmp.name)
        self.dir = root / "stick"
        self.dir.mkdir()
        self.home = root / "home"
        self.home.mkdir()
        self.bin = root / "bin"
        self.bin.mkdir()
        fake = self.bin / "mat2"
        fake.write_text(self.FAKE_MAT2)
        fake.chmod(0o755)
        self.env = dict(ENV, PATH=f"{self.bin}:{os.environ['PATH']}", FAKE_DRIVE=str(self.dir),
                        HOME=str(self.home), NIZHO_CONVERT_UNSANDBOXED="1")
        self.photo = self.dir / "photo.jpg"
        from PIL import Image
        Image.new("RGB", (64, 48), (200, 30, 30)).save(self.photo)

    def tearDown(self):
        self.tmp.cleanup()

    def names(self):
        return sorted(p.name for p in self.dir.iterdir())

    def clean(self, env=None):
        return subprocess.run([sys.executable, str(SCRIPT), "clean", str(self.photo)], capture_output=True,
                              text=True, env=env or self.env)

    def test_clean_runs_mat2_outside_the_files_folder(self):
        before = self.photo.read_bytes()
        r = self.clean()
        self.assertEqual(r.returncode, 0, r.stderr)
        self.assertEqual(self.names(), ["photo (cleaned).jpg", "photo.jpg"], "no scratch folder left behind")
        self.assertEqual(self.photo.read_bytes(), before)
        work = self.home / ".cache" / "nizho-convert"
        self.assertEqual(oct(work.stat().st_mode & 0o777), "0o700")
        self.assertEqual(list(work.iterdir()), [], "its scratch folder is removed")

    def test_the_copy_is_made_with_bytes_only_and_never_overwrites(self):
        from unittest import mock
        mod = load_script()
        (self.dir / "photo (cleaned).jpg").write_bytes(b"keep me")

        def refuse(*a, **k):
            raise PermissionError(1, "Operation not permitted")
        old = dict(os.environ)
        os.environ.update(PATH=self.env["PATH"], HOME=str(self.home), NIZHO_CONVERT_UNSANDBOXED="1")
        try:
            with mock.patch("os.chmod", refuse), mock.patch("os.chown", refuse), \
                 mock.patch("shutil.copystat", refuse), mock.patch("shutil.copymode", refuse), \
                 mock.patch("shutil.copy2", refuse), mock.patch("os.rename", refuse), mock.patch("os.link", refuse):
                made = mod.convert_one(str(self.photo), "clean")
        finally:
            os.environ.clear()
            os.environ.update(old)
        self.assertEqual([p.name for p in made], ["photo (cleaned) (1).jpg"])
        self.assertEqual((self.dir / "photo (cleaned).jpg").read_bytes(), b"keep me")
        self.assertTrue(made[0].stat().st_size > 0)

    def test_a_link_planted_by_the_converter_is_refused(self):
        secret = Path(self.tmp.name) / "private-key"
        secret.write_text("PRIVATE")
        r = self.clean(dict(self.env, FAKE_DRIVE="", FAKE_PLANT=str(secret)))
        self.assertEqual(r.returncode, 1)
        self.assertEqual(self.names(), ["photo.jpg"], "nothing was copied")
        mod = load_script()
        link = Path(self.tmp.name) / "link.jpg"
        link.symlink_to(secret)
        with self.assertRaises(RuntimeError):
            mod.put_file(link, self.dir / "out.jpg")
        self.assertFalse((self.dir / "out.jpg").exists())
        self.assertFalse(mod.is_plain_file(link))

    def test_put_file_never_removes_or_replaces_a_file_that_is_there(self):
        from unittest import mock
        mod = load_script()
        made = Path(self.tmp.name) / "made.jpg"
        made.write_bytes(b"new")
        final = self.dir / "x.jpg"
        final.write_bytes(b"theirs")
        with self.assertRaises(RuntimeError):
            mod.put_file(made, final)
        self.assertEqual(final.read_bytes(), b"theirs")
        with mock.patch("os.link", side_effect=PermissionError(1, "Operation not permitted")):
            with self.assertRaises(RuntimeError):
                mod.put_file(made, final)
        self.assertEqual(final.read_bytes(), b"theirs")
        self.assertTrue(made.exists())

    def test_put_file_links_then_removes_the_original(self):
        from unittest import mock
        mod = load_script()
        made = Path(self.tmp.name) / "made.jpg"
        made.write_bytes(b"new")
        with mock.patch("os.link", wraps=os.link) as link:
            mod.put_file(made, self.dir / "y.jpg")
        link.assert_called_once()
        self.assertEqual((self.dir / "y.jpg").read_bytes(), b"new")
        self.assertFalse(made.exists())
        self.assertEqual((self.dir / "y.jpg").stat().st_nlink, 1)

    def test_a_full_drive_is_named_and_leaves_no_partial_file(self):
        import errno
        from unittest import mock
        mod = load_script()
        made = Path(self.tmp.name) / "made.jpg"
        made.write_bytes(b"new")
        with mock.patch("os.link", side_effect=PermissionError(1, "x")), \
             mock.patch("shutil.copyfileobj", side_effect=OSError(errno.ENOSPC, "No space left on device")):
            with self.assertRaises(RuntimeError) as ctx:
                mod.put_file(made, self.dir / "z.jpg")
        self.assertEqual(str(ctx.exception), "there is no space left on the drive")
        self.assertEqual(self.names(), ["photo.jpg"])

    def test_a_failure_says_so_on_stderr_and_exits_nonzero(self):
        env = dict(self.env, FAKE_DRIVE="/")   # mat2 fails wherever it works
        r = self.clean(env)
        self.assertEqual(r.returncode, 1)
        self.assertEqual(r.stderr.strip(), "nizho-convert: Couldn't clean photo.jpg: permission was refused for this change")
        self.assertEqual(self.names(), ["photo.jpg"])

    def test_every_failing_path_prints_a_line(self):
        r = convert("clean", str(self.dir / "a.mkv"))   # not a kind of file mat2 handles here
        self.assertEqual(r.returncode, 1)
        self.assertIn("Couldn't clean a.mkv", r.stderr)
        r = convert("merge-pdf", str(self.dir / "x.pdf"), str(self.dir / "y.pdf"))
        self.assertEqual(r.returncode, 1)
        self.assertIn("Couldn't merge", r.stderr)

    def test_the_home_folder_is_hidden_wherever_it_is_but_never_a_system_folder(self):
        import os, tempfile
        from unittest import mock
        mod = load_script()

        def hidden(home):
            with mock.patch.dict(os.environ, {"HOME": home}):
                args = mod.sandbox_prefix("/tmp/scratch-for-test")
            return {args[i + 1] for i, a in enumerate(args) if a == "--tmpfs"} - {"/run", "/tmp", "/dev/shm", *mod.USER_DATA_DIRS}

        with tempfile.TemporaryDirectory() as d:
            real = os.path.join(d, "real-home")
            os.mkdir(real)
            link = os.path.join(d, "link-home")
            os.symlink(real, link)
            self.assertEqual(hidden(real), {real})
            self.assertIn(real, hidden(link), "a home that is a link is hidden through its target")
        for home in ("", "relative/home", "/", "//", "/usr", "/usr/", "/etc", "/proc", "/var", "/var/", "/run"):
            self.assertEqual(hidden(home), set(), home)

    def test_a_full_drive_is_named_when_a_tiff_is_saved(self):
        import errno
        from types import SimpleNamespace
        from unittest import mock
        mod = load_script()

        class Picture:
            def save(self, f, kind, **extra):
                raise OSError("encoder error -2 when writing image file")
        dst = Path(self.dir) / "x.tiff"
        for free, code in ((0, errno.ENOSPC), (1 << 30, None)):
            with mock.patch.object(mod.os, "fstatvfs", return_value=SimpleNamespace(f_bavail=free, f_frsize=1)):
                with self.assertRaises(OSError) as caught:
                    mod.save_tiff(Picture(), dst)
            self.assertEqual(caught.exception.errno, code)

    def test_each_error_gets_its_own_honest_wording(self):
        import errno
        from unittest import mock
        mod = load_script()
        self.assertEqual(mod.explain(RuntimeError("bwrap: No permissions to create new namespace")), "the sandbox could not start")
        self.assertEqual(mod.explain(RuntimeError("bwrap: execvp mat2: No such file or directory")),
                         "the tool it needs (mat2) could not be found")
        # A made-up line (it can come from a crafted file) is never reworded as advice.
        self.assertNotIn("tool it needs", mod.explain(RuntimeError("bwrap: execvp rm -rf ~: No such file or directory")))
        self.assertEqual(mod.explain(PermissionError(errno.EPERM, "Operation not permitted")), "permission was refused for this change")
        self.assertEqual(mod.explain(RuntimeError("PermissionError: [Errno 1] Operation not permitted: 'x'")), "permission was refused for this change")
        self.assertEqual(mod.explain(PermissionError(errno.EACCES, "Permission denied")), "permission was refused")
        self.assertEqual(mod.explain(OSError(errno.ENOSPC, "No space left on device")), "there is no space left on a drive it needed")
        self.assertEqual(mod.explain(RuntimeError("it isn't a file")), "it isn't a file")
        # a read-only drive is only ever reported for the output folder, never read out of converter text
        self.assertNotEqual(mod.explain(RuntimeError("ffmpeg: Read-only file system")), "the drive is read-only")
        self.assertEqual(mod.write_problem(OSError(errno.EROFS, "Read-only file system"), self.dir), "the drive is read-only")
        self.assertEqual(mod.write_problem(PermissionError(errno.EACCES, "x"), self.dir), "this folder can't be written to")
        self.assertEqual(mod.write_problem(OSError(errno.ENOSPC, "x"), self.dir), "there is no space left on the drive")
        # EPERM names the drive only on a FAT file system
        self.assertEqual(mod.write_problem(PermissionError(errno.EPERM, "x"), self.dir), "permission was refused for this change")
        with mock.patch.object(mod, "fs_type", return_value="vfat"):
            self.assertEqual(mod.write_problem(PermissionError(errno.EPERM, "x"), self.dir),
                             "this drive (FAT/exFAT) can't keep file permissions")

    def test_polish_wording_and_plain_file_messages(self):
        import errno
        mod = load_script()
        # only a message that STARTS with "bwrap: " is the sandbox failing; a file name with it in is not
        self.assertNotEqual(mod.explain(RuntimeError("cannot read my-bwrap: notes.txt")), "the sandbox could not start")
        self.assertEqual(mod.explain(OSError(errno.ENOSPC, "No space left on device")),
                         "there is no space left on a drive it needed")
        made = Path(self.tmp.name) / "locked.jpg"
        made.write_bytes(b"x")
        made.chmod(0)
        try:
            if os.geteuid() != 0:
                with self.assertRaises(RuntimeError) as ctx:
                    mod.put_file(made, self.dir / "o.jpg")
                self.assertEqual(str(ctx.exception), "permission was refused")
        finally:
            made.chmod(0o600)
        pipe = Path(self.tmp.name) / "fifo"
        os.mkfifo(pipe)
        with self.assertRaises(RuntimeError) as ctx:
            mod.put_file(pipe, self.dir / "p.jpg")
        self.assertEqual(str(ctx.exception), mod.NOT_PLAIN)
        from unittest import mock
        made.write_bytes(b"x")
        final = self.dir / "q.jpg"
        final.write_bytes(b"theirs")
        with mock.patch("os.link", side_effect=PermissionError(1, "x")):
            with self.assertRaises(RuntimeError) as ctx:
                mod.put_file(made, final)
        self.assertEqual(str(ctx.exception), "a file with that name appeared")

    def test_a_private_original_stays_private(self):
        self.photo.chmod(0o600)
        r = self.clean()
        self.assertEqual(r.returncode, 0, r.stderr)
        self.assertEqual(oct((self.dir / "photo (cleaned).jpg").stat().st_mode & 0o777), "0o600")

    def test_results_are_read_and_written_without_following_links(self):
        mod = load_script()
        victim = Path(self.tmp.name) / "victim.txt"
        victim.write_text("SECRET")
        link = Path(self.tmp.name) / "ocr.txt"
        link.symlink_to(victim)
        with self.assertRaises(RuntimeError):
            mod.read_scratch(link)
        out = Path(self.tmp.name) / "text.txt"
        out.symlink_to(victim)
        mod.write_scratch(out, "mine")
        self.assertEqual(victim.read_text(), "SECRET", "the file behind the link is untouched")
        self.assertFalse(out.is_symlink())
        self.assertEqual(out.read_text(), "mine")

    def test_text_recognition_with_a_tesseract_that_plants_links(self):
        from PIL import Image
        mod = load_script()
        victim = Path(self.tmp.name) / "victim.txt"
        victim.write_text("SECRET")
        fake = self.bin / "tesseract"
        fake.write_text("#!/usr/bin/env python3\nimport os, sys\n"
                        f"os.symlink({str(victim)!r}, 'text.txt')\n"
                        f"os.symlink({str(victim)!r}, sys.argv[2] + '.txt')\n")
        fake.chmod(0o755)
        scratch = Path(self.tmp.name) / "scratch"
        scratch.mkdir()
        pic = scratch / "p.png"
        Image.new("RGB", (20, 20), "white").save(pic)
        from unittest import mock
        with mock.patch.dict(os.environ, {"PATH": self.env["PATH"], "NIZHO_CONVERT_UNSANDBOXED": "1"}):
            with self.assertRaises(RuntimeError):
                mod.ocr(scratch, pic)
            self.assertEqual(victim.read_text(), "SECRET")
            # the planted text.txt is replaced, never written through
            (scratch / "ocr.txt").unlink()
            fake.write_text("#!/usr/bin/env python3\nimport os, sys\n"
                            f"os.path.lexists('text.txt') or os.symlink({str(victim)!r}, 'text.txt')\n"
                            "open(sys.argv[2] + '.txt', 'w').write('HELLO there')\n")
            out = mod.read_text(scratch, pic, "image")
        self.assertEqual(victim.read_text(), "SECRET")
        self.assertEqual(out.read_text().strip(), "HELLO there")

    def test_old_work_folders_are_removed_and_links_are_not_followed(self):
        import time
        from unittest import mock
        mod = load_script()
        base = self.home / ".cache" / "nizho-convert"
        base.mkdir(parents=True, mode=0o700)
        old, new, other = base / ".nizho-convert-oldwork1", base / ".nizho-convert-newwork1", base / "keep-me"
        for d in (old, new, other):
            d.mkdir()
            (d / "f").write_text("x")
        long_ago = time.time() - 3 * 86400
        for d in (old, other):
            os.utime(d, (long_ago, long_ago))
        victim = Path(self.tmp.name) / "victim-dir"
        victim.mkdir()
        (victim / "f").write_text("x")
        (base / ".nizho-convert-linkto_1").symlink_to(victim)
        os.utime(base / ".nizho-convert-linkto_1", (long_ago, long_ago), follow_symlinks=False)
        with mock.patch.dict(os.environ, {"HOME": str(self.home)}):
            mod.work_folder()
        self.assertFalse(old.exists())
        self.assertTrue(new.exists() and other.exists(), "only old scratch folders are removed")
        self.assertTrue((victim / "f").exists(), "a link is not followed")

    def test_a_relative_link_left_in_scratch_is_never_bound_for_the_next_stage(self):
        mod = load_script()
        base = Path.home() / ".cache"
        base.mkdir(exist_ok=True)
        top = Path(tempfile.mkdtemp(prefix="nizho-test-", dir=base))
        try:
            (top / "secret.txt").write_text("SECRET")
            probe = base / f"{top.name}.txt"
            probe.write_text("GP")
            scratch = Path(tempfile.mkdtemp(prefix=".nizho-convert-", dir=top))
            (scratch / "a.txt").symlink_to("../secret.txt")
            (scratch / "b.txt").symlink_to(f"../../{probe.name}")
            (scratch / "plain.txt").write_text("OWN")
            for name in ("a.txt", "b.txt"):
                self.assertEqual(mod.files_in(scratch, ["cat", name]), [], name)
            self.assertEqual(mod.files_in(scratch, ["cat", str(scratch / "a.txt")]), [])
            if shutil.which("bwrap") and subprocess.run(["bwrap", "--ro-bind", "/", "/", "true"], capture_output=True).returncode == 0:
                for name in ("a.txt", "b.txt"):
                    done = subprocess.run(mod.sandbox_prefix(scratch, inputs=mod.files_in(scratch, ["cat", name])) + ["cat", name],
                                          capture_output=True, text=True)
                    self.assertNotEqual(done.returncode, 0)
                    self.assertNotIn("SECRET", done.stdout)
                    self.assertNotIn("GP", done.stdout)
                done = subprocess.run(mod.sandbox_prefix(scratch) + ["cat", "plain.txt"], capture_output=True, text=True)
                self.assertEqual(done.stdout, "OWN")
        finally:
            (base / f"{top.name}.txt").unlink(missing_ok=True)
            shutil.rmtree(top, ignore_errors=True)

    def test_a_result_gets_its_own_mode_without_execute_bits(self):
        mod = load_script()
        made = Path(self.tmp.name) / "made.jpg"
        made.write_bytes(b"x")
        made.chmod(0o755)
        mod.put_file(made, self.dir / "m.jpg")
        self.assertEqual(oct((self.dir / "m.jpg").stat().st_mode & 0o777), "0o644")

    def test_an_archive_holding_only_a_link_is_refused(self):
        import zipfile
        mod = load_script()
        z = self.dir / "a.zip"
        info = zipfile.ZipInfo("link")
        info.create_system = 3
        info.external_attr = (0o120777 << 16)
        with zipfile.ZipFile(z, "w") as zf:
            zf.writestr(info, "../../etc/passwd")
        from unittest import mock
        with mock.patch.dict(os.environ, {"NIZHO_CONVERT_UNSANDBOXED": "1", "HOME": str(self.home)}):
            try:
                mod.extract_archive(str(z))
            except RuntimeError:
                pass
        self.assertEqual([n for n in self.names() if n != "a.zip" and n != "photo.jpg"], [])

    def test_fs_type_reads_the_mount_table(self):
        mod = load_script()
        self.assertTrue(mod.fs_type(self.dir))
        self.assertEqual(mod.fs_type("/nonexistent/x/y") != "", mod.fs_type("/") != "")

    @unittest.skipUnless(shutil.which("bwrap") and subprocess.run(["bwrap", "--ro-bind", "/", "/", "true"], capture_output=True).returncode == 0,
                         "needs a working bubblewrap")
    def test_the_sandbox_hides_home_and_binds_only_the_work_folder(self):
        mod = load_script()
        base = Path.home() / ".cache"
        base.mkdir(exist_ok=True)
        top = Path(tempfile.mkdtemp(prefix="nizho-test-", dir=base))
        try:
            (top / "sibling-secret").write_text("S")
            sentinel = base / f"{top.name}.txt"
            sentinel.write_text("S")
            scratch = Path(tempfile.mkdtemp(prefix=".w-", dir=top))
            code = ("import os,sys\n"
                    "open('made.txt','w').write('ok')\n"
                    f"print(os.path.exists({str(top / 'sibling-secret')!r}), os.path.exists({str(sentinel)!r}),"
                    " os.listdir(os.environ['HOME'])==['made.txt'])\n")
            done = subprocess.run(mod.sandbox_prefix(scratch) + [sys.executable, "-I", "-c", code],
                                  capture_output=True, text=True)
            self.assertEqual(done.returncode, 0, done.stderr)
            self.assertEqual(done.stdout.split(), ["False", "False", "True"])
            self.assertTrue((scratch / "made.txt").exists())
        finally:
            (base / f"{top.name}.txt").unlink(missing_ok=True)
            shutil.rmtree(top, ignore_errors=True)


def has_gio():
    return subprocess.run([sys.executable, "-c", "from gi.repository import Gio"], capture_output=True).returncode == 0


FAKE_SYSTEMD = """
import json, sys
from gi.repository import Gio, GLib
XML = ("<node><interface name='org.freedesktop.systemd1.Manager'><method name='StartTransientUnit'>"
       "<arg type='s' direction='in'/><arg type='s' direction='in'/><arg type='a(sv)' direction='in'/>"
       "<arg type='a(sa(sv))' direction='in'/><arg type='o' direction='out'/></method></interface></node>")
def call(conn, sender, path, iface, method, args, inv):
    name, mode, props, aux = args.unpack()
    print(json.dumps({"name": name, "mode": mode, "props": dict(props)}), flush=True)
    inv.return_value(GLib.Variant("(o)", ("/org/freedesktop/systemd1/job/1",)))
def on_bus(conn, name):
    conn.register_object("/org/freedesktop/systemd1", Gio.DBusNodeInfo.new_for_xml(XML).interfaces[0], call, None, None)
Gio.bus_own_name(Gio.BusType.SESSION, "org.freedesktop.systemd1", 0, on_bus, lambda *a: print("ready", flush=True), None)
GLib.timeout_add_seconds(30, sys.exit)
GLib.MainLoop().run()
"""
ASK_SYSTEMD = """
import json, os, subprocess, sys
from importlib.machinery import SourceFileLoader
from importlib.util import module_from_spec, spec_from_loader
manager = subprocess.Popen([sys.executable, sys.argv[1]], stdout=subprocess.PIPE, text=True)
assert manager.stdout.readline() == "ready\\n"
loader = SourceFileLoader("nizho_convert", "SCRIPT")
mod = module_from_spec(spec_from_loader("nizho_convert", loader))
loader.exec_module(mod)
mod.share_memory()
said = json.loads(manager.stdout.readline())
manager.kill()
print(json.dumps(dict(said, pid=os.getpid())))
"""


@unittest.skipUnless(shutil.which("bwrap") and subprocess.run(["bwrap", "--ro-bind", "/", "/", "true"], capture_output=True).returncode == 0,
                     "needs a working bubblewrap")
class BoxTest(unittest.TestCase):
    """What a converter that a crafted file has taken over can do in the box."""

    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self.tmp.cleanup)
        self.dir = Path(self.tmp.name)
        self.mod = load_script()

    def inside(self, code):
        done = subprocess.run(self.mod.sandbox_prefix(self.dir) + [sys.executable, "-I", "-c", code],
                              capture_output=True, text=True, timeout=60)
        return (done.stdout + done.stderr).strip()

    @unittest.skipIf(os.geteuid() == 0, "the kernel does not count root's processes")
    def test_a_converter_can_not_start_processes_without_end(self):
        got = self.inside("import subprocess\nn = 0\ntry:\n    for n in range(900): subprocess.Popen(['sleep', '1'])\n"
                          "    print('no limit')\nexcept OSError: print(n)")
        self.assertRegex(got, r"^\d+$")
        self.assertTrue(100 < int(got) <= self.mod.MAX_PROCESSES, got)

    def test_memory_of_a_converter_is_limited_and_it_leaves_no_crash_dump(self):
        got = self.inside("import resource as r; print(r.getrlimit(r.RLIMIT_CORE)[1], r.getrlimit(r.RLIMIT_DATA)[1])").split()
        self.assertEqual(got[0], "0")
        self.assertTrue(0 < int(got[1]) <= max(3 << 30, os.sysconf("SC_PHYS_PAGES") * os.sysconf("SC_PAGE_SIZE") // 2), got)

    def test_a_small_computer_still_gives_a_conversion_three_gigabytes(self):
        # A 4K 10-bit video needs up to 2.9 GiB.
        import resource
        from unittest import mock
        unlimited = (resource.RLIM_INFINITY, resource.RLIM_INFINITY)
        with mock.patch.object(self.mod.os, "sysconf", lambda name: 4096 if name == "SC_PAGE_SIZE" else (4 << 30) // 4096), \
                mock.patch.object(self.mod.resource, "getrlimit", lambda kind: unlimited):
            self.assertIn(f"ulimit -d {(3 << 30) // 1024} ", self.mod.box_limits()[2])

    def test_a_video_that_needs_too_much_memory_is_not_called_damaged(self):
        from unittest import mock
        for line in ("x265 [error]: Memory allocation error", "Failed to allocate frame", "[h264] Cannot allocate memory"):
            said = f"echo '{line}' >&2; echo 'Terminating thread with return code -1 (Invalid data found when processing input)' >&2; exit 1"
            with mock.patch.object(self.mod, "boxed", lambda scratch, cmd: ["sh", "-c", said]), \
                    self.assertRaises(RuntimeError) as failed:
                self.mod.run_ffmpeg(self.dir, ["ffmpeg"], 1.0, None)
            self.assertEqual(self.mod.explain(failed.exception),
                             "this file needs more memory than one conversion may use on this computer", line)

    def test_no_program_runs_without_an_end(self):
        """gs and mat2 had no time limit, nor the picture workers: a file made to hang them kept them busy for ever."""
        import time
        from unittest import mock
        for tool, job in (("gs", ("a.pdf", "smaller-pdf")), ("mat2", ("a.pdf", "clean")), ("pdftoppm", ("a.pdf", "png"))):
            bin_dir = self.dir / f"bin-{tool}"
            bin_dir.mkdir()
            (bin_dir / tool).write_text("#!/bin/sh\nexec sleep 60\n")
            (bin_dir / tool).chmod(0o755)
            (self.dir / "a.pdf").write_bytes(b"%PDF-1.4")
            began = time.monotonic()
            with mock.patch.dict(os.environ, {"PATH": f"{bin_dir}:{os.environ['PATH']}", "NIZHO_CONVERT_UNSANDBOXED": "1",
                                              "HOME": str(self.dir)}), \
                    mock.patch.object(self.mod, "TOTAL_TIME", 1):
                self.mod.start_clock()
                with self.assertRaises(RuntimeError) as late:
                    self.mod.convert_one(str(self.dir / job[0]), job[1])
            self.assertEqual(str(late.exception), f"{tool} took too long and was stopped")
            self.assertLess(time.monotonic() - began, 30)
        self.mod.start_clock()
        self.assertEqual([p.name for p in self.dir.iterdir() if p.name.startswith((".nizho-convert", "a "))], [])

    def test_the_time_limit_counts_all_programs_of_one_file(self):
        from unittest import mock
        with mock.patch.object(self.mod, "TOTAL_TIME", 2):
            self.mod.start_clock()
            with self.assertRaises(RuntimeError) as late:
                for _ in range(8):
                    self.mod.run(self.dir, ["sleep", "0.5"], timeout=60)
            self.assertIn("took too long", str(late.exception))
        self.mod.start_clock()
        self.mod.run(self.dir, ["sleep", "0.1"])                       # the next file starts with a full clock

    def test_all_programs_together_have_one_memory_limit(self):
        """The real busctl against a stand-in for systemd on a bus of its own: the message must be one that systemd
        takes, for this process, and its limit must not undercut what one program may use."""
        from unittest import mock
        if not shutil.which("busctl") or not shutil.which("dbus-run-session") or not has_gio():
            self.skipTest("needs busctl, dbus-run-session and python3-gobject")
        runtime = self.dir / "run"
        (runtime / "systemd").mkdir(parents=True)
        (runtime / "systemd" / "private").touch()
        (self.dir / "manager.py").write_text(FAKE_SYSTEMD)
        (self.dir / "ask.py").write_text(ASK_SYSTEMD.replace("SCRIPT", str(SCRIPT)))
        done = subprocess.run(["dbus-run-session", "--", sys.executable, str(self.dir / "ask.py"), str(self.dir / "manager.py")],
                              env=dict(ENV, XDG_RUNTIME_DIR=str(runtime)), capture_output=True, text=True, timeout=60)
        self.assertEqual(done.returncode, 0, done.stderr)
        got = json.loads(done.stdout)
        self.assertTrue(got["name"].endswith(".scope"))
        self.assertEqual((got["mode"], got["props"]["PIDs"], got["props"]["OOMPolicy"]), ("fail", [got["pid"]], "continue"))
        self.assertGreaterEqual(got["props"]["MemoryMax"], self.mod.process_memory())
        self.assertLessEqual(got["props"]["MemoryMax"], self.mod.process_memory() + (1 << 30))
        # Without a user session nothing is asked and nothing fails.
        with mock.patch.dict(os.environ, {"XDG_RUNTIME_DIR": str(self.dir)}), \
                mock.patch.object(self.mod.subprocess, "run", side_effect=AssertionError("asked for a scope")):
            self.mod.share_memory()
        self.assertIsNone(self.mod.CGROUP[0])

    def test_a_program_ended_for_the_memory_of_all_is_told_plainly(self):
        events = self.dir / "memory.events"
        events.write_text("low 0\nmax 9\noom 1\noom_kill 1\noom_group_kill 0\n")
        self.mod.CGROUP[0] = self.dir
        self.assertEqual(self.mod.programs_out_of_memory(), 1)
        with self.assertRaises(RuntimeError) as old:                   # that one was an earlier file's
            self.mod.run(self.dir, ["sh", "-c", "exit 1"])
        self.assertEqual(str(old.exception), "sh failed")
        with self.assertRaises(RuntimeError) as killed:
            self.mod.run(self.dir, ["sh", "-c", f"echo oom_kill 2 > '{events}'; kill -9 $$"])
        self.assertEqual(str(killed.exception), "this file needs more memory than one conversion may use on this computer")

    def test_a_stopped_program_leaves_nothing_running(self):
        long = f"sleep {10 ** 8 + os.getpid()}"   # a length of its own, so that another copy of these tests is not counted
        with self.assertRaises(RuntimeError):
            self.mod.run(self.dir, ["sh", "-c", f"{long} & {long}"], timeout=1)
        left = subprocess.run(["pgrep", "-fx", long], capture_output=True, text=True).stdout
        self.assertEqual(left, "")

    def test_a_flood_of_messages_is_not_kept_in_memory(self):
        import resource
        flood = "import sys\nfor _ in range(4000): sys.stderr.write('x' * 65535 + chr(10))\nsys.exit('the end')"
        before = resource.getrusage(resource.RUSAGE_SELF).ru_maxrss
        with self.assertRaises(RuntimeError) as failed:
            self.mod.run(self.dir, [sys.executable, "-I", "-c", flood])
        self.assertEqual(str(failed.exception), "the end")
        self.assertLess(resource.getrusage(resource.RUSAGE_SELF).ru_maxrss - before, 100_000)   # KiB; the flood is 256 MB

    def test_the_second_way_to_the_home_folders_is_hidden(self):
        from unittest import mock
        real = os.path.isdir
        with mock.patch.object(os.path, "isdir", lambda p: p in ("/sysroot", "/var/log") or real(p)):
            args = self.mod.sandbox_prefix(self.dir)
        for folder in ("/sysroot", "/var/log"):
            self.assertIn(("--tmpfs", folder), list(zip(args, args[1:])))

    def test_the_environment_stays_outside(self):
        from unittest import mock
        with mock.patch.dict(os.environ, {"SOME_TOKEN": "secret-value", "LC_ALL": "C.UTF-8"}):
            got = self.inside("import os; print(sorted(os.environ))")
        self.assertNotIn("SOME_TOKEN", got)
        self.assertNotIn("DBUS_SESSION_BUS_ADDRESS", got)
        self.assertIn("LC_ALL", got)

    def test_folders_in_memory_can_not_be_filled_without_end(self):
        for folder in ("/tmp", "/dev/shm", "/run"):
            got = self.inside(f"import os; v = os.statvfs({folder!r}); print(v.f_blocks * v.f_frsize)")
            self.assertTrue(0 < int(got) <= 512 << 20, (folder, got))

    def test_a_picture_from_the_box_is_not_decoded_outside_it(self):
        from PIL import Image
        from unittest import mock
        see_through = Image.new("RGBA", (9, 9), (1, 2, 3, 0))
        for name, im, extra, alpha in (("a", see_through, {}, True), ("b", see_through.convert("LA"), {}, True),
                                       ("c", see_through.convert("RGB"), {}, False), ("d", Image.new("P", (9, 9)), {}, False),
                                       ("e", Image.new("P", (9, 9)), {"transparency": 0}, True)):
            p = self.dir / f"{name}.png"
            im.save(p, **extra)
            with mock.patch.object(Image, "open", side_effect=AssertionError("decoded outside the box")):
                self.assertEqual(self.mod.has_alpha(p), alpha, name)
        (self.dir / "link.png").symlink_to(self.dir / "a.png")
        with self.assertRaises(OSError):
            self.mod.has_alpha(self.dir / "link.png")

    def test_a_missing_tool_is_still_named(self):
        with self.assertRaises(RuntimeError) as caught:
            self.mod.run(self.dir, ["nizho-no-such-tool"])
        self.assertIn("nizho-no-such-tool: not found", str(caught.exception))
        self.assertEqual(self.mod.explain(RuntimeError("box: line 1: exec: soffice: not found")),
                         "the tool it needs (soffice) could not be found")


@unittest.skipUnless(shutil.which("bwrap"), "needs bubblewrap")
class NothingLostTest(unittest.TestCase):
    """Names, links and folders that made a copy fail, lack something, or reach the person's other files."""

    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self.tmp.cleanup)
        self.dir = Path(self.tmp.name)

    def picture(self, path):
        from PIL import Image
        path.parent.mkdir(exist_ok=True)
        Image.new("RGB", (64, 48), (200, 30, 30)).save(path)
        return path

    def ok(self, *args):
        r = convert(*map(str, args))
        self.assertEqual(r.returncode, 0, r.stderr)

    def test_a_link_that_leads_nowhere_does_not_block_the_name(self):
        p = self.picture(self.dir / "x.png")
        (self.dir / "x.jpg").symlink_to("/nowhere/y")
        self.ok("jpg", p)
        self.assertTrue((self.dir / "x (1).jpg").is_file())

    def test_the_longest_name_and_a_percent_sign_in_a_folder(self):
        self.ok("rotate", self.picture(self.dir / ("a" * 251 + ".png")), "left")
        self.assertEqual(len(list(self.dir.glob("a*.png"))), 2)
        if shutil.which("ffmpeg"):
            p = self.picture(self.dir / "100%done" / "y.png")
            self.ok("avif", p)
            p.unlink()
            self.ok("png", p.with_suffix(".avif"))

    def test_a_copy_of_a_private_file_is_private(self):
        p = self.picture(self.dir / "id.png")
        p.chmod(0o600)
        self.ok("jpg", p)
        self.ok("rotate", p, "left")
        for made in set(self.dir.iterdir()) - {p}:
            self.assertEqual(made.stat().st_mode & 0o077, 0, made.name)

    def test_a_zip_holds_everything_or_is_not_made(self):
        old = self.dir / "a.dat"
        old.write_text("x")
        os.utime(old, (0, 0))   # a ZIP knows no year before 1980
        self.ok("zip", old)
        if os.geteuid() == 0:
            return
        (self.dir / "f" / "locked").mkdir(parents=True)
        (self.dir / "f" / "locked").chmod(0)
        self.addCleanup((self.dir / "f" / "locked").chmod, 0o700)
        r = convert("zip-all", str(self.dir / "f"), str(old))
        self.assertEqual(r.returncode, 1)
        self.assertIn("the folder locked could not be read", r.stderr)

    def test_an_archive_can_not_name_a_hidden_folder_or_link_beside_itself(self):
        import tarfile, zipfile
        with zipfile.ZipFile(self.dir / "photos.zip", "w") as z:
            z.writestr(".bashrc.d/x", "echo")
        (self.dir / "private.txt").write_text("P")
        with tarfile.open(self.dir / "b.tar", "w") as t:
            for name, kind, to in (("top", tarfile.DIRTYPE, ""), ("top/l", tarfile.SYMTYPE, "../private.txt")):
                info = tarfile.TarInfo(name)
                info.type, info.linkname, info.mode = kind, to, 0o755
                t.addfile(info)
        self.ok("extract", self.dir / "photos.zip")
        self.ok("extract", self.dir / "b.tar")
        self.assertFalse((self.dir / ".bashrc.d").exists())
        self.assertTrue((self.dir / "photos" / ".bashrc.d" / "x").is_file())
        self.assertFalse((self.dir / "b" / "top" / "l").exists(), "it does not lead to private.txt")

    def test_work_a_killed_run_left_beside_the_file_goes_after_a_day(self):
        import time
        p = self.picture(self.dir / "x.png")
        old, new = self.dir / ".nizho-convert-abcd_123", self.dir / ".nizho-convert-abcd_124"
        for d in (old, new):
            d.mkdir()
            (d / "copy").write_text("x")
        os.utime(old, (time.time() - 2 * 86400,) * 2)
        self.ok("jpg", p)
        self.assertFalse(old.exists())
        self.assertTrue(new.exists())


if __name__ == "__main__":
    unittest.main()
