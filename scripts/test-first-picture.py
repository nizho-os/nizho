"""nizho-first-picture: which picture it shows, for which desktop, and that its pictures fit the wallpaper.

    python3 -I scripts/test-first-picture.py

Builds the program (skipped without gcc, wayland-scanner or libjpeg) and asks it with --which. Whether the picture is
really seen before Plasma's own needs a session: desktop/first-picture is tried in a hidden one, not here.
"""
import hashlib
import os
import struct
import subprocess
import tempfile
import types
import unittest
import zlib
from pathlib import Path
from urllib.parse import quote

ROOT = Path(__file__).resolve().parent.parent
HERE = ROOT / "desktop" / "first-picture"
PICTURES = HERE / "pictures"
RIBBON = "file:///usr/share/wallpapers/Nizho-Ribbon/contents/images/dynamic.avif"
BIN = None


def setUpModule():
    global BIN, TMP
    TMP = tempfile.TemporaryDirectory()
    out = Path(TMP.name) / "nizho-first-picture"
    r = subprocess.run(["sh", str(HERE / "build.sh"), str(out)], capture_output=True, text=True)
    if r.returncode == 0:
        BIN = out
    elif os.environ.get("CI"):
        raise RuntimeError(r.stderr)
    else:
        print("not built here:", r.stderr.strip().splitlines()[-1:])


def tearDownModule():
    TMP.cleanup()


def desk(i, screen=0, plugin="com.github.zzag.dynamic", kind="org.kde.plasma.folder", **settings):
    lines = [f"[Containments][{i}]", f"lastScreen={screen}", f"plugin={kind}", f"wallpaperplugin={plugin}", ""]
    if plugin == "com.github.zzag.dynamic":
        settings = {"Image": RIBBON, "ManualLatitude": "13.08", "ManualLongitude": "80.27", **settings}
    lines += [f"[Containments][{i}][Wallpaper][{plugin}][General]"] + [f"{k}={v}" for k, v in settings.items()] + ["", ""]
    return "\n".join(lines)


def png(w, h, alpha=None):
    part = lambda kind, data: struct.pack(">I", len(data)) + kind + data + struct.pack(">I", zlib.crc32(kind + data))
    pixel = bytes([10, 120, 90] + ([alpha] if alpha is not None else []))
    return (b"\x89PNG\r\n\x1a\n" + part(b"IHDR", struct.pack(">IIBBBBB", w, h, 8, 2 if alpha is None else 6, 0, 0, 0))
            + part(b"IDAT", zlib.compress((b"\0" + pixel * w) * h)) + part(b"IEND", b""))


def turned(jpg, orientation):
    exif = b"Exif\0\0II*\0\x08\0\0\0" + struct.pack("<HHHIHHI", 1, 0x0112, 3, 1, orientation, 0, 0)
    return jpg[:2] + b"\xff\xe1" + struct.pack(">H", len(exif) + 2) + exif + jpg[2:]


class Which(unittest.TestCase):
    def which(self, desks, play=False, now=1798367400, files=None, size="1920x1080"):     # 27 December 2026, 10:30 UTC
        if not BIN:
            self.skipTest("not built")
        with tempfile.TemporaryDirectory() as tmp:
            d = Path(tmp)
            (d / "home/.config").mkdir(parents=True)
            (d / "run").mkdir()
            if desks is not None:
                (d / "home/.config/plasma-org.kde.plasma.desktop-appletsrc").write_text("".join(desks))
            for name, text in (files or {}).items():
                (d / "home/.config" / name).write_text(text)
            if play:
                (d / "run/nizho-start.ini").write_text("[General]\nplay=true\n")
            r = subprocess.run([BIN, "--which", size], capture_output=True, text=True, timeout=10,
                               env={"HOME": str(d / "home"), "XDG_RUNTIME_DIR": str(d / "run"), "NIZHO_FIRST_DIR": str(PICTURES),
                                    "NIZHO_FIRST_NOW": str(now), "TZ": "Asia/Kolkata"})
            self.assertEqual(r.returncode, 0, r.stderr)
            return r.stdout.strip().removeprefix(str(PICTURES) + "/")

    def test_the_light_of_the_hour_at_the_place(self):
        midnight = 1798309800                       # 27 December 2026, 00:00 in Chennai (sunrise 6:28, sunset 17:49)
        seen = {h: self.which([desk(1)], now=midnight + h * 3600) for h in (0, 3, 12, 22)}
        self.assertEqual({h: s.split()[1] for h, s in seen.items()}, {0: "0", 3: "0", 12: "3", 22: "0"})
        # and on the other side of the world it is another light at the same moment
        self.assertNotEqual(self.which([desk(1, ManualLongitude="-99.7")], now=midnight + 12 * 3600).split()[1], "3")

    def test_it_rests_folded_only_when_the_ribbon_is_about_to_open(self):
        self.assertFalse(self.which([desk(1)]).endswith(" rests"))
        self.assertTrue(self.which([desk(1)], play=True).endswith(" rests"))
        self.assertFalse(self.which([desk(1, NizhoReveal="false")], play=True).endswith(" rests"))
        still = {"kdeglobals": "[KDE]\nAnimationDurationFactor=0\n"}
        self.assertFalse(self.which([desk(1)], play=True, files=still).endswith(" rests"))

    def test_nothing_with_what_it_cannot_show_as_plasma_does(self):
        for desks in ([desk(1), desk(2, screen=1, plugin="org.kde.color")], [desk(1), desk(2, screen=1, ManualLatitude="60.17")],
                      [desk(1, plugin="org.kde.slideshow", Image="file:///usr/share/x.jpg")], [desk(1, AutoDetectLocation="true")],
                      [desk(1, Image="file:///home/u/my.avif")], [desk(1, Image=RIBBON + "#../../x")], [desk(1, Image=RIBBON + "#unknown")],
                      [desk(1, FillMode="1")], [desk(1, plugin="org.kde.image")]):
            self.assertEqual(self.which(desks), "nothing", desks)

    def test_emerald_waves_in_the_dark_look_at_any_hour(self):
        for h in (0, 12):
            self.assertEqual(self.which([desk(1, Image=RIBBON + "#emerald")], now=1798309800 + h * 3600), "emerald-waves 0 0 0.000")
        self.assertEqual(self.which([desk(1, Image=RIBBON + "#emerald")], play=True), "emerald-waves 0 0 0.000 rests")

    def own(self, data, name="my picture.png", play=False, **settings):
        with tempfile.TemporaryDirectory() as tmp:
            f = Path(tmp) / name
            f.parent.mkdir(parents=True, exist_ok=True)
            f.write_bytes(data)
            where = "file://" + quote(str(f if "/contents/" not in str(f) else Path(str(f).split("/contents/")[0])))
            return self.which([desk(1, plugin="org.kde.image", Image=where, **settings)], play=play).replace(tmp + "/", "")

    def test_the_persons_own_picture_as_it_is(self):
        self.assertEqual(self.own(png(4, 3)), "my picture.png at 4x3")
        self.assertEqual(self.own(png(4, 3), play=True), "my picture.png at 4x3")     # only the Ribbon opens
        jpg = (PICTURES / "dynamic/3.jpg").read_bytes()
        self.assertEqual(self.own(jpg, "me.jpg"), "me.jpg at 1920x1080")
        self.assertEqual(self.own(turned(jpg, 1), "me.jpg"), "me.jpg at 1920x1080")

    def test_nothing_when_plasma_would_show_it_in_another_way(self):
        jpg = (PICTURES / "dynamic/3.jpg").read_bytes()
        for data in (png(4, 3, alpha=128), turned(jpg, 6), jpg[:200], b"", b"RIFF1234WEBPVP8 "):
            self.assertEqual(self.own(data), "nothing")
        self.assertEqual(self.own(png(4, 3), FillMode="6"), "nothing")
        self.assertEqual(self.which([desk(1, plugin="org.kde.image", Image="file:///nowhere/me.jpg")]), "nothing")

    def test_a_small_file_with_a_huge_picture_is_not_unpacked(self):
        """Its header is enough to say no: the program stays small."""
        def photo(w, h, passes=True):       # one colour, one bit for each 8 x 8 block; PASSES: stored in several
            part = lambda kind, data: bytes([0xff, kind]) + struct.pack(">H", len(data) + 2) + data
            kinds = [(1, 0x11), (2, 0x11), (3, 0x11)]
            table = bytes([1] + [0] * 15)
            blocks = ((w + 7) // 8) * ((h + 7) // 8) * 3
            return (b"\xff\xd8" + part(0xdb, bytes([0]) + b"\x10" * 64) + part(0xc2 if passes else 0xc0, struct.pack(">BHHB", 8, h, w, 3) + b"".join(bytes([i, s, 0]) for i, s in kinds))
                    + part(0xc4, b"\0" + table + b"\0") + part(0xc4, b"\x10" + table + b"\0")
                    + part(0xda, bytes([3]) + b"".join(bytes([i, 0]) for i, _ in kinds) + bytes([0, 0 if passes else 63, 0]))
                    + b"\0" * (blocks // 8 * (1 if passes else 2) + 8) + b"\xff\xd9")
        row = b"\0" * (1 + 3 * 8000)
        z = zlib.compressobj(9)
        big = b"".join(z.compress(row) for _ in range(8000)) + z.flush()
        part = lambda kind, data: struct.pack(">I", len(data)) + kind + data + struct.pack(">I", zlib.crc32(kind + data))
        big = b"\x89PNG\r\n\x1a\n" + part(b"IHDR", struct.pack(">IIBBBBB", 8000, 8000, 8, 2, 0, 0, 0)) + part(b"IDAT", big) + part(b"IEND", b"")
        for what, data, want, most in (("a photo in passes", photo(12000, 12000), None, 80), ("a drawing", big, None, 80), ("too many dots", photo(20000, 12000, False), None, 80),
                                       ("a normal photo in passes", photo(6000, 4000), "2250x1500", 220), ("the same in one", photo(6000, 4000, False), "2250x1500", 80)):
            self.assertLess(len(data), 3_000_000, what)
            with tempfile.TemporaryDirectory() as tmp:
                d = Path(tmp)
                (d / "home/.config").mkdir(parents=True)
                (d / "p").write_bytes(data)
                (d / "home/.config/plasma-org.kde.plasma.desktop-appletsrc").write_text(desk(1, plugin="org.kde.image", Image=f"file://{d}/p"))
                with subprocess.Popen([BIN or self.skipTest("not built"), "--which", "1920x1080"], stdout=subprocess.PIPE, text=True,
                                      env={"HOME": str(d / "home"), "XDG_RUNTIME_DIR": str(d)}) as p:
                    said = p.stdout.read().strip()
                    _, status, used = os.wait4(p.pid, 0)
                    p.returncode = os.waitstatus_to_exitcode(status)
                self.assertEqual((p.returncode, said), (0, f"{d}/p at {want}" if want else "nothing"), what)
                self.assertLess(used.ru_maxrss // 1024, most, f"{what}: MB")

    def test_a_wallpaper_package_gives_the_size_plasma_takes(self):
        with tempfile.TemporaryDirectory() as tmp:
            d = Path(tmp) / "Pack/contents/images"
            d.mkdir(parents=True)
            for size in ("1280x800", "1920x1080", "3840x2160", "1080x1920"):
                (d / f"{size}.png").write_bytes(png(2, 2))
            want = lambda size: self.which([desk(1, plugin="org.kde.image", Image=f"file://{tmp}/Pack/")], size=size).rsplit("/", 1)[1].split(".")[0]
            self.assertEqual({s: want(s) for s in ("1920x1080", "1920x1200", "2880x1620", "1080x1920")},
                             {"1920x1080": "1920x1080", "1920x1200": "1280x800", "2880x1620": "3840x2160", "1080x1920": "1080x1920"})
            # 1920 and 3840 fit it alike: which one Plasma takes hangs on the order of its list
            self.assertEqual(self.which([desk(1, plugin="org.kde.image", Image=f"file://{tmp}/Pack/")], size="2560x1440"), "nothing")
            (d.parent / "images_dark").mkdir()
            self.assertEqual(self.which([desk(1, plugin="org.kde.image", Image=f"file://{tmp}/Pack/")]), "nothing")

    def test_what_belongs_to_no_screen_or_no_desktop_does_not_count(self):
        others = [desk(1), desk(2, screen=-1, plugin="org.kde.image"), desk(3, plugin="org.kde.image", kind="org.kde.panel")]
        self.assertTrue(self.which(others).startswith("dynamic "))

    def test_a_new_account_gets_the_ribbon_at_the_place_that_was_found(self):
        place = {"nizhowallpaperrc": "[Location]\nLatitude=13.08\nLongitude=80.27\n"}
        self.assertEqual(self.which(None, files=place), self.which([desk(1)]))
        dark = {"nizhowallpaperrc": f"[Default]\nImage={RIBBON}#emerald\n" + place["nizhowallpaperrc"]}
        self.assertEqual(self.which(None, files=dark, play=True), "emerald-waves 0 0 0.000 rests")


class Pictures(unittest.TestCase):
    def test_they_were_made_from_the_wallpaper_that_ships(self):
        made = list(PICTURES.glob("*/made-from"))
        self.assertTrue(made)
        for f in made:
            for line in f.read_text().splitlines():
                want, name = line.split()
                have = hashlib.sha256((ROOT / "desktop/wallpapers" / name).read_bytes()).hexdigest()
                self.assertEqual(have, want, f"{name} changed: run desktop/first-picture/make-pictures.sh again ({f.parent.name})")

    def test_every_light_has_both_and_they_stay_small(self):
        for d in (p for p in PICTURES.iterdir() if p.is_dir()):
            used = {line.split()[4] for line in (d / "schedule").read_text().splitlines()}
            self.assertEqual({p.name for p in d.glob("*.jpg")}, {f"{n}{k}.jpg" for n in used for k in ("", "-rest")})
            self.assertLess(sum(p.stat().st_size for p in d.glob("*.jpg")), 6_000_000)


class Wiring(unittest.TestCase):
    def test_the_image_has_it_and_the_wallpaper_ends_it(self):
        text = (ROOT / "Containerfile").read_text()
        for line in ("COPY --from=wheel-builder /out/first/ /\n",
                     "systemctl --global enable nizho-first-picture.service", "-- python3 -I /tmp/first-picture/patch-shown.py $w $only;"):
            self.assertIn(line, text)
        unit = (HERE / "nizho-first-picture.service").read_text()
        for line in ("After=plasma-kwin_wayland.service", "WantedBy=plasma-kwin_wayland.service", "RemainAfterExit=yes", "MemoryMax=512M", "NoNewPrivileges=yes"):
            self.assertIn(line + "\n", unit)
        self.assertNotIn("Before=", unit)       # nothing waits for it
        self.assertIn('"/nizho-desktop-shown.ini"', (HERE / "NizhoShown.qml").read_text())
        self.assertIn("/nizho-desktop-shown.ini", (HERE / "nizho-first-picture.c").read_text())
        # KWin shrinks and fades a normal window that goes; the picture must not move when it does
        self.assertIn('LAYER_BOTTOM, "splash")', (HERE / "nizho-first-picture.c").read_text())
        # a note of the session before must not end the next one's picture at once
        env = (ROOT / "system/plasma-env/nizho-wallpaper.sh").read_text()
        self.assertRegex(env, r"(?m)^rm -f .*/nizho-desktop-shown\.ini.*/nizho-bar-shown\.ini")


class Patch(unittest.TestCase):
    """Both plugins say that they are on the screen; a version that does not fit changes nothing."""

    def setUp(self):
        self.patch = types.ModuleType("patch_shown")
        self.patch.__file__ = str(HERE / "patch-shown.py")
        exec((HERE / "patch-shown.py").read_text(), self.patch.__dict__)
        self.dir = Path(self.enterContext(tempfile.TemporaryDirectory()))
        self.files = {p: self.dir / p / "contents/ui/main.qml" for p in self.patch.PLUGINS}
        for p, f in self.files.items():
            f.parent.mkdir(parents=True)
            f.write_text("Item {\n" + self.patch.PLUGINS[p][0] + "    }\n}\n")
        os.link(self.files["org.kde.image"], self.dir / "slideshow.qml")

    def test_both_once_and_no_other_name_of_the_file(self):
        self.patch.main(str(self.dir), str(HERE))
        for f in self.files.values():
            self.assertEqual(f.read_text().count("id: nizhoShown"), 1)
            self.assertTrue((f.parent / "nizho/NizhoShown.qml").is_file())
        self.assertNotIn("nizhoShown", (self.dir / "slideshow.qml").read_text())
        with self.assertRaises(SystemExit):
            self.patch.main(str(self.dir), str(HERE))

    def test_nothing_when_one_does_not_fit(self):
        self.files["org.kde.image"].write_text("Item {}\n")
        with self.assertRaises(SystemExit):
            self.patch.main(str(self.dir), str(HERE))
        self.assertNotIn("nizhoShown", self.files["com.github.zzag.dynamic"].read_text())


if __name__ == "__main__":
    unittest.main(verbosity=1)
