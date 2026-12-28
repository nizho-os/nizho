#!/usr/bin/env python3
"""nizho-wallpaper-still: a version without the moving wallpaper shows Nizho's still picture, a later one moves again."""
import os
import re
import shutil
import subprocess
import tempfile
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
MOVING = "com.github.zzag.dynamic"
RIBBON = "file:///usr/share/wallpapers/Nizho-Ribbon/contents/images/dynamic.avif"
OWN = "file:///home/someone/Pictures/lake.jpg"
SETTINGS = f"""[ActionPlugins][0]
RightButton;NoModifier=org.kde.contextmenu

[Containments][1]
activityId=a
lastScreen=0
plugin=org.kde.plasma.folder
wallpaperplugin={MOVING}

[Containments][1][Applets][5]
plugin=org.nizho.widget.clock

[Containments][1][Wallpaper][{MOVING}][General]
Image={RIBBON}
ManualLatitude=22.53

[Containments][12]
lastScreen=1
plugin=org.kde.plasma.folder
wallpaperplugin={MOVING}

[Containments][12][Wallpaper][org.kde.image][General]
FillMode=2
Image={OWN}
PreviewImage=x

[Containments][12][Wallpaper][{MOVING}][General]
Image={RIBBON}

[Containments][20]
plugin=org.kde.plasma.folder
wallpaperplugin=org.kde.image

[Containments][20][Wallpaper][org.kde.image][General]
Image={OWN}

[ScreenMapping]
itemsOnDisabledScreens=
"""
LOCK = f"[Greeter]\nWallpaperPlugin={MOVING}\n\n[Greeter][Wallpaper][{MOVING}][General]\nImage={RIBBON}\n"
# KDE's two small programs, so the test runs without KDE.
TOOL = '''#!/usr/bin/env python3
import configparser, sys
a = sys.argv[1:]
f, k = a[a.index("--file") + 1], a[a.index("--key") + 1]
g = "][".join(a[i + 1] for i, x in enumerate(a) if x == "--group")
c = configparser.ConfigParser(interpolation=None, delimiters=("=",)); c.optionxform = str; c.read(f)
if "kread" in sys.argv[0]:
    print(c.get(g, k, fallback="")); sys.exit()
if not c.has_section(g): c.add_section(g)
if "--delete" in a: c.remove_option(g, k)
else: c.set(g, k, a[-1])
c.write(open(f, "w"), space_around_delimiters=False)
'''


def sections(text):
    out, now = {}, None
    for line in text.splitlines():
        if line.startswith("["):
            now = out.setdefault(line, {})
        elif "=" in line:
            key, value = line.split("=", 1)
            assert key not in now, line
            now[key] = value
    return out


class Still(unittest.TestCase):
    def setUp(self):
        self.home = Path(self.enterContext(tempfile.TemporaryDirectory(prefix="nizho-still-")))
        (self.home / "bin").mkdir()
        for name in ("kreadconfig6", "kwriteconfig6"):
            (self.home / "bin" / name).write_text(TOOL)
            (self.home / "bin" / name).chmod(0o755)
        self.config = self.home / ".config"
        self.config.mkdir()
        self.file = self.config / "plasma-org.kde.plasma.desktop-appletsrc"
        self.lock = self.config / "kscreenlockerrc"
        self.note = self.config / "nizho/wallpaper-still"
        self.file.write_text(SETTINGS)
        self.file.chmod(0o600)
        self.lock.write_text(LOCK)

    def run_it(self, plugin, tool="nizho-wallpaper-still", *args):
        env = {"PATH": f"{self.home}/bin:/usr/bin:/bin", "HOME": str(self.home),
               "NIZHO_WALLPAPER_PLUGIN_DIR": str(self.home if plugin else self.home / "none")}
        done = subprocess.run(["bash", ROOT / "system" / tool, *args], env=env, capture_output=True, text=True, timeout=20)
        self.assertEqual((done.returncode, done.stderr), (0, ""))
        self.assertEqual([p.name for p in self.config.iterdir() if "nizho-" in p.name and p.name != "nizho-look"], [], "no copy left behind")

    def test_with_the_plugin_nothing_happens(self):
        self.run_it(True)
        self.assertEqual((self.file.read_text(), self.lock.read_text(), self.note.exists()), (SETTINGS, LOCK, False))

    def test_a_new_account(self):
        self.file.unlink()
        self.lock.unlink()
        self.run_it(False)
        self.assertFalse(self.note.exists())

    def test_the_still_picture_and_back(self):
        for look, picture in ((None, "Dark"), ("light", "Light")):
            with self.subTest(look=look):
                self.file.write_text(SETTINGS)
                self.lock.write_text(LOCK)
                if look:
                    (self.config / "nizho-look").write_text(look + "\n")
                self.run_it(False)
                was, now = sections(SETTINGS), sections(self.file.read_text())
                for n in ("1", "12"):
                    self.assertEqual(now[f"[Containments][{n}]"].pop("wallpaperplugin"), "org.kde.image")
                    self.assertEqual(was[f"[Containments][{n}]"].pop("wallpaperplugin"), MOVING)
                    self.assertEqual(now[f"[Containments][{n}][Wallpaper][org.kde.image][General]"].pop("Image"), f"file:///usr/share/wallpapers/Nizho-{picture}")
                was["[Containments][12][Wallpaper][org.kde.image][General]"].pop("Image")
                was["[Containments][1][Wallpaper][org.kde.image][General]"] = {}
                self.assertEqual(now, was, "nothing else changes")
                self.assertEqual(self.file.stat().st_mode & 0o777, 0o600)
                greeter = sections(self.lock.read_text())
                self.assertEqual(greeter["[Greeter]"]["WallpaperPlugin"], "org.kde.image")
                self.assertEqual(greeter["[Greeter][Wallpaper][org.kde.image][General]"]["Image"], f"file:///usr/share/wallpapers/Nizho-{picture}")
                # The next sign-ins change nothing more.
                before = self.file.read_text(), self.lock.read_text(), self.note.read_text()
                self.run_it(False)
                self.assertEqual((self.file.read_text(), self.lock.read_text(), self.note.read_text()), before)
                # A version that has it again.
                self.run_it(True)
                back = sections(self.file.read_text())
                self.assertEqual(back.pop("[Containments][1][Wallpaper][org.kde.image][General]"), {})
                self.assertEqual(back, sections(SETTINGS))
                self.assertEqual(sections(self.lock.read_text())["[Greeter]"]["WallpaperPlugin"], MOVING)
                self.assertFalse(self.note.exists())

    def test_the_still_picture_is_like_the_one_that_moved(self):
        """Emerald Waves and the Ribbon, set by the look or picked by hand, whatever the look is; the lock screen too."""
        emerald, waves = RIBBON + "#emerald", RIBBON.replace("dynamic", "emerald-waves")
        for look, image, note, noted, want in (
                ("dark", emerald, emerald, True, "Dark"), ("light", RIBBON, RIBBON, True, "Light"),
                ("dark", RIBBON, "", True, "Light"), ("light", emerald, "", True, "Dark"), ("light", waves, "", True, "Dark"),
                ("dark", RIBBON, "", False, "Dark"),                    # from before Emerald Waves: the look set it
                ("light", "file:///home/someone/day.avif", "", True, "Light")):
            with self.subTest(look=look, image=image, note=note, noted=noted):
                settings = SETTINGS.replace(f"Image={RIBBON}\n", f"Image={image}\nNizhoDefault={note}\n")
                lock = LOCK.replace(RIBBON, image)
                self.file.write_text(settings)
                self.lock.write_text(lock)
                (self.config / "nizho-look").write_text(look + "\n")
                (self.config / "nizhowallpaperrc").write_text("[Default]\nNoted=true\n" if noted else "")
                self.run_it(False)
                still = f"file:///usr/share/wallpapers/Nizho-{want}"
                now = sections(self.file.read_text())
                self.assertEqual({now[f"[Containments][{n}][Wallpaper][org.kde.image][General]"]["Image"] for n in ("1", "12")}, {still})
                self.assertEqual(sections(self.lock.read_text())["[Greeter][Wallpaper][org.kde.image][General]"]["Image"], still)
                self.run_it(True)
                back = sections(self.file.read_text())
                self.assertEqual(back.pop("[Containments][1][Wallpaper][org.kde.image][General]"), {})
                self.assertEqual(back, sections(settings))
                self.assertEqual(sections(self.lock.read_text())["[Greeter]"]["WallpaperPlugin"], MOVING)

    def test_a_picture_chosen_meanwhile_stays(self):
        self.run_it(False)
        still = "file:///usr/share/wallpapers/Nizho-Dark"
        self.file.write_text(self.file.read_text().replace(still, OWN))
        self.lock.write_text(self.lock.read_text().replace(still, OWN))
        chosen = self.file.read_text(), self.lock.read_text()
        self.run_it(True)
        self.assertEqual((self.file.read_text(), self.lock.read_text()), chosen)
        self.assertFalse(self.note.exists())

    def test_the_other_look_meanwhile_does_not_count_as_chosen(self):
        self.run_it(False)
        self.file.write_text(self.file.read_text().replace("Nizho-Dark", "Nizho-Light"))
        self.run_it(True)
        self.assertEqual(sections(self.file.read_text())["[Containments][1]"]["wallpaperplugin"], MOVING)

    def test_a_desktop_that_appears_later(self):
        self.run_it(False)
        self.file.write_text(self.file.read_text() + f"\n[Containments][30]\nwallpaperplugin={MOVING}\n")
        self.run_it(False)
        self.assertEqual(sorted(l.split("\t")[0] for l in self.note.read_text().splitlines()), ["1", "12", "30", "lock"])
        self.run_it(True)
        now = sections(self.file.read_text())
        self.assertEqual([now[f"[Containments][{n}]"]["wallpaperplugin"] for n in ("1", "12", "30")], [MOVING] * 3)
        self.assertEqual(now["[Containments][12][Wallpaper][org.kde.image][General]"]["Image"], OWN)

    def test_it_runs_before_plasma_and_before_prepare(self):
        text = (ROOT / "system/plasma-env/nizho-wallpaper.sh").read_text()
        self.assertLess(text.index("nizho-wallpaper-still"), text.index("nizho-wallpaper prepare"))
        self.assertIn("COPY system/nizho-wallpaper-still /usr/libexec/nizho-wallpaper-still\n", (ROOT / "Containerfile").read_text())


if __name__ == "__main__":
    unittest.main()
