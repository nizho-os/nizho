#!/usr/bin/env python3
"""No part of ours may stop an update: when it does not fit, the image gets KDE's or Fedora's own part, whole.

    python3 -I scripts/test-left-out-parts.py
    NIZHO_FEDORA=DIR python3 scripts/test-left-out-parts.py      the same on Fedora's real files

Runs the build steps of the Containerfile on a pretend image in a temporary folder. For each part: with files that
fit it goes in; with files that somebody changed the step still goes on, Fedora's files are byte for byte what they
were, the note is written, and after the last step nothing in the image points to what is missing. DIR holds unpacked
Fedora packages (usr/, etc/): plasma-workspace, plasma-desktop, plasma-wallpapers-dynamic. Without it, small
stand-ins are used.
"""
import importlib.util
import os
import re
import shutil
import subprocess
import tempfile
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
BUILD = ROOT / "system/build"
TEXT = (ROOT / "Containerfile").read_text()
FINAL = TEXT[TEXT.index("\nFROM quay.io/fedora/fedora-bootc:${FEDORA_VERSION}"):]
REAL = os.environ.get("NIZHO_FEDORA")
LOCK = "usr/share/plasma/shells/org.kde.plasma.desktop/contents/lockscreen"
CLIP = "usr/lib64/qt6/qml/org/kde/plasma/private/clipboard"
MOVING = "usr/share/plasma/wallpapers/com.github.zzag.dynamic"
KWIN = "usr/lib64/qt6/plugins/kwin/plugins"
PARTS = {f[0]: f[1:] for f in (l.split("\t") for l in (BUILD / "parts.tsv").read_text().splitlines() if not l.startswith("#"))}


def module(path):
    spec = importlib.util.spec_from_file_location(path.stem.replace("-", "_"), path)
    mod = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(mod)
    return mod


def steps(text, words):
    """The RUN steps that hold these words, as the shell gets them."""
    found = []
    for run in re.findall(r"^RUN ((?:.*\\\n(?:\s*#.*\n)*)*.*)$", text, re.M):
        run = re.sub(r"(?m)^\s*#.*\n", "", run)
        if words in run:
            found.append(re.sub(r"--mount=\S+\s+(\\\n\s*)?", "", run))
    return found


def step(words, text=FINAL):
    found = steps(text, words)
    assert len(found) == 1, f"{len(found)} build steps with {words!r}"
    return found[0]


def snapshot(folder):
    out = {}
    for p in sorted(folder.rglob("*")):
        if p.is_symlink():
            out[str(p.relative_to(folder))] = os.readlink(p)
        elif p.is_file():
            out[str(p.relative_to(folder))] = (p.stat().st_mode & 0o7777, p.read_bytes())
    return out


class Image(unittest.TestCase):
    """A pretend image: Fedora's files, and a shell whose /usr, /etc and /tmp are in a temporary folder."""

    def setUp(self):
        self.dir = Path(self.enterContext(tempfile.TemporaryDirectory(prefix="nizho-parts-")))
        self.root, self.bin, self.tmp = self.dir / "image", self.dir / "bin", self.dir / "tmp"
        for d in (self.root, self.bin, self.tmp):
            d.mkdir()
        # The repository under a name without spaces: the steps do not quote /tmp/part.
        self.repo = self.dir / "repo"
        self.repo.symlink_to(ROOT)
        self.said = ""

    def fake(self, name, text):
        (self.bin / name).write_text("#!/bin/sh\n" + text + "\n")
        (self.bin / name).chmod(0o755)

    def fedora(self, *folders):
        for folder in folders:
            to = self.root / folder
            if REAL:
                shutil.copytree(Path(REAL) / folder, to, symlinks=True)
                continue
            to.mkdir(parents=True)
            if folder == LOCK:
                patch = module(ROOT / "desktop/lockscreen/nizho-lockscreen-patch.py")
                (to / "LockScreenUi.qml").write_text("\n".join(old for old, _ in patch.EDITS))
                (to / "config.xml").write_text("<kcfg/>\n")
            elif folder == CLIP:
                shutil.copy(ROOT / "scripts/test-clipboard-popup.py", self.tmp / "clip.py")
                text = (self.tmp / "clip.py").read_text()
                (to / "KlipperPopup.qml").write_text(re.search(r'QML = """(.*?)"""', text, re.S).group(1))
                (to / "qmldir").write_text("module x\nprefer :/qt/qml/x/\nKlipperPopup 1.0 KlipperPopup.qml\n")
            elif folder == MOVING:
                (to / "contents/ui").mkdir(parents=True)
                (to / "contents/config").mkdir()
                (to / "metadata.json").write_text("{}\n")
                source = (ROOT / "desktop/wallpapers/dynamic/patch-location.py").read_text()
                scope = {}
                exec(source[source.index("PATCHES = {"):source.index("\ndone = {}")], scope)
                for name, changes in scope["PATCHES"].items():
                    (to / "contents/ui" / name).write_text("".join(old for old, _ in changes))
                (to / "contents/config/main.xml").write_text(
                    '<kcfg xmlns="http://www.kde.org/standards/kcfg/1.0">\n  <group name="General">\n    <entry name="AutoDetectLocation" type="Bool">\n'
                    '      <default>true</default>\n    </entry>\n  </group>\n</kcfg>\n')

    def path(self, name):
        return self.root / name

    def run_step(self, text, **env):
        places = {"/tmp/part": self.repo / "system/build", "/tmp/lockscreen": self.repo / "desktop/lockscreen", "/tmp/patch-popup.sh": self.repo / "desktop/clipboard/patch-popup.sh",
                  "/tmp/patch-location.py": self.tmp / "patch-location.py", "/tmp/nizho-ribbon.avif": self.tmp / "nizho-ribbon.avif",
                  "/tmp/dock": self.tmp / "dock", "/tmp/paste": self.tmp / "paste", "/tmp/kwin": self.tmp / "kwin"}
        for name in sorted(places, key=len, reverse=True):
            text = re.sub(re.escape(name) + r"(?![\w-])", f"\0{places[name]}", text)
        text = re.sub(r"(?<![\w.}/$\0])/(usr|etc)/", lambda m: f"{self.root}/{m.group(1)}/", text).replace("\0", "")
        text = text.replace("swipes/. /;", f"swipes/. {self.root}/;")
        done = subprocess.run(["bash", "-c", text], capture_output=True, text=True, cwd=self.dir, timeout=120,
                              env={"PATH": f"{self.bin}:/usr/bin:/bin", "NIZHO_ROOT": str(self.root), "HOME": str(self.dir), "TMPDIR": str(self.tmp), **env})
        self.said = done.stdout + done.stderr
        return done.returncode

    def out(self):
        notes = self.root / "usr/share/nizho/left-out"
        return {p.name: p.read_text().strip() for p in notes.iterdir()} if notes.is_dir() else {}

    def change(self, folder):
        """Somebody else changed the files: one more space before every line of the text files."""
        for p in (self.root / folder).rglob("*"):
            if p.suffix in (".qml", ".xml", ".desktop") or p.name == "qmldir":
                p.write_text("".join(" " + l for l in p.read_text().splitlines(keepends=True)))

    def fits_or_is_left_out(self, part, words, folder, patched, **env):
        """The step on files that fit, on changed files, and with the switch that spoils them."""
        text = step(words)
        before = snapshot(self.root / folder)
        self.assertEqual(self.run_step(text, **env), 0, self.said)
        self.assertEqual(self.out(), {})
        self.assertNotEqual(snapshot(self.root / folder), before)
        self.assertIn(patched[1], self.path(patched[0]).read_text())
        for way in ("changed", "switch"):
            with self.subTest(way=way):
                shutil.rmtree(self.root)
                self.root.mkdir()
                self.fedora(folder)
                if way == "changed":
                    self.change(folder)
                before = snapshot(self.root / folder)
                more = {**env, "NIZHO_BREAK": part} if way == "switch" else env
                self.assertEqual(self.run_step(text, **more), 0, self.said)
                self.assertEqual(list(self.out()), [part], self.said)
                self.assertTrue(self.out()[part])
                self.assertIn(f"::warning::left out of this image: {part}", self.said)
                self.assertEqual(snapshot(self.root / folder), before, "KDE's part is whole")


class KdesFiles(Image):
    def test_lock_screen(self):
        self.fedora(LOCK)
        self.fits_or_is_left_out("lockscreen", "nizho-lockscreen-patch.py", LOCK, (LOCK + "/LockScreenUi.qml", "scale: clock.scale"))

    def test_clipboard_popup(self):
        (self.tmp / "paste").mkdir()
        self.fedora(CLIP)
        self.fits_or_is_left_out("clipboard-paste", "patch-popup.sh", CLIP, (CLIP + "/KlipperPopup.qml", "nizho-paste"))

    def test_without_the_program_that_pastes_the_popup_is_not_touched(self):
        (self.tmp / "paste/usr/share/nizho/left-out").mkdir(parents=True)
        (self.tmp / "paste/usr/share/nizho/left-out/paste-program").write_text("error: x\n")
        self.fedora(CLIP)
        before = snapshot(self.root / CLIP)
        self.assertEqual(self.run_step(step("patch-popup.sh")), 0, self.said)
        self.assertEqual(self.out(), {"paste-program": "error: x"})
        self.assertEqual(snapshot(self.root / CLIP), before)

    def wallpaper(self, **env):
        shutil.copy(ROOT / "desktop/wallpapers/dynamic/patch-location.py", self.tmp)
        (self.tmp / "nizho-ribbon.avif").write_text("x")
        self.fake("dnf", "exit 0")
        self.fake("rpm", "exit 0")
        self.fake("magick", 'for last; do :; done; echo picture > "$last"')
        return self.run_step(step("nizho-ribbon.avif["), **env)

    def finish(self, **env):
        self.assertEqual(self.run_step(step("nizho-part finish"), **env), 0, self.said)

    def test_the_moving_wallpaper(self):
        self.fedora(MOVING)
        self.assertEqual(self.wallpaper(), 0, self.said)
        self.assertEqual(self.out(), {})
        self.assertIn("Loader {\n        id: automaticLocationProvider", self.path(MOVING + "/contents/ui/main.qml").read_text())
        self.assertRegex(self.path(MOVING + "/contents/config/main.xml").read_text(), r'(?s)AutoDetectLocation".*?<default>false<')
        self.finish()
        self.assertTrue(self.path(MOVING).is_dir())

    def never_unpatched(self):
        self.assertEqual(list(self.out()), ["moving-wallpaper"], self.said)
        self.finish()
        self.assertFalse(self.path(MOVING).exists(), "the plugin as it comes asks the location service")
        self.assertFalse(self.path("usr/share/wallpapers/Nizho-Ribbon").exists())
        stills = [p.name for p in self.path("usr/share/wallpapers").iterdir()]
        self.assertEqual(len(stills), 4, "the still pictures are there")

    def test_the_last_step_stops_when_the_plugin_is_there_as_it_comes(self):
        self.fedora(MOVING)
        self.assertNotEqual(self.run_step(step("nizho-part finish")), 0, "it asks the location service")
        self.assertIn("asks the location service", self.said)

    def test_the_unpatched_wallpaper_is_never_in_the_image(self):
        self.fedora(MOVING)
        self.change(MOVING)
        self.assertEqual(self.wallpaper(), 0, self.said)
        self.never_unpatched()

    def test_nor_when_a_new_file_of_it_asks_for_the_place(self):
        self.fedora(MOVING)
        self.path(MOVING + "/contents/ui/Place.qml").write_text("import QtPositioning\nPositionSource {}\n")
        self.assertEqual(self.wallpaper(), 0, self.said)
        self.never_unpatched()

    def test_nor_when_the_place_is_no_longer_a_setting(self):
        self.fedora(MOVING)
        xml = self.path(MOVING + "/contents/config/main.xml")
        xml.write_text(xml.read_text().replace("AutoDetectLocation", "LocateMe"))
        self.assertEqual(self.wallpaper(), 0, self.said)
        self.never_unpatched()


class OtherPrograms(Image):
    def test_a_kwin_plugin_for_another_kwin_is_left_out(self):
        plugin = self.tmp / "kwin/out/swipes" / KWIN / "nizho-gestures.so"
        plugin.parent.mkdir(parents=True)
        plugin.write_text("x")
        (self.tmp / "kwin/kwin-version").write_text("6.8.4-3.fc44")
        text = step("nizho-part out swipes")
        self.fake("rpm", "printf 6.8.4-3.fc44")
        self.assertEqual(self.run_step(text), 0, self.said)
        self.assertEqual(self.out(), {})
        self.assertTrue(self.path(KWIN + "/nizho-gestures.so").exists())
        shutil.rmtree(self.root)
        self.root.mkdir()
        self.fake("rpm", "printf 6.8.5-1.fc44")
        self.assertEqual(self.run_step(text), 0, self.said)
        self.assertEqual(self.out(), {"swipes": "built for KWin 6.8.4-3.fc44, but the image has 6.8.5-1.fc44"})
        self.assertFalse(self.path(KWIN).exists())

    def dock(self, ours, net=True):
        """ours: what dnf does with our package, "installs", "refuses" or "says nothing". net: Fedora's server answers."""
        (self.tmp / "dock").mkdir()
        (self.tmp / "dock/crystal-dock-2.16.0-1.nizho4.fc44.x86_64.rpm").touch()
        dock = self.root / "usr/bin/crystal-dock"
        dock.parent.mkdir(parents=True)
        do = {"installs": f"echo crystal-dock-2.16.0-1.nizho4 > {dock}", "says nothing": ":",
              "refuses": 'echo "Error: nothing provides libLayerShellQtInterface.so.6" >&2; exit 1'}[ours]
        theirs = f"echo crystal-dock-2.16.0-1.fc44 > {dock}; chmod 755 {dock}" if net else 'echo "Failed to download metadata" >&2; exit 1'
        self.fake("rpm", f"cat {dock}")
        self.fake("dnf", f"case $* in */crystal-dock*.rpm) {do} ;; *' crystal-dock') {theirs} ;; esac")
        code = self.run_step(step("nizho-part try dock"))
        return code, dock.read_text().strip() if dock.exists() else ""

    def test_our_dock(self):
        self.assertEqual(self.dock("installs"), (0, "crystal-dock-2.16.0-1.nizho4"), self.said)
        self.assertEqual(self.out(), {})

    def test_fedoras_dock_when_ours_does_not_install(self):
        self.assertEqual(self.dock("refuses"), (0, "crystal-dock-2.16.0-1.fc44"), self.said)
        self.assertIn("nothing provides", self.out()["dock"])

    def test_fedoras_dock_is_not_taken_for_ours(self):
        self.assertEqual(self.dock("says nothing"), (0, "crystal-dock-2.16.0-1.fc44"), self.said)
        self.assertIn("still the one of Fedora", self.out()["dock"])

    def test_a_download_that_fails_stops_the_build_and_costs_no_part(self):
        code, _ = self.dock("installs", net=False)
        self.assertNotEqual(code, 0)
        self.assertEqual(self.out(), {})


class FedoraChanges(Image):
    def test_the_calendar_reminders(self):
        name = "etc/xdg/autostart/org.kde.kalendarac.desktop"
        for way in ("fits", "changed", "switch", "gone"):
            with self.subTest(way=way):
                shutil.rmtree(self.root)
                file = self.path(name)
                file.parent.mkdir(parents=True)
                text = "[Desktop Entry]\nExec=kalendarac\n"
                if way == "changed":
                    text = text.replace("Exec=", "Exec=env X=1 ")
                if way != "gone":
                    file.write_text(text)
                env = {"NIZHO_BREAK": "calendar-memory"} if way == "switch" else {}
                self.assertEqual(self.run_step(step("try calendar-memory "), **env), 0, self.said)
                self.assertEqual(list(self.out()), [] if way == "fits" else ["calendar-memory"], self.said)
                if way == "gone":
                    self.assertFalse(file.exists())
                else:
                    self.assertEqual(file.read_text(), text.replace("Exec=kalendarac", "Exec=/usr/libexec/nizho-kalendarac-if-used") if way == "fits" else text)

    def test_typing_needs_fedoras_tables(self):
        names = ["applications/fcitx5-wayland-launcher.desktop", "m17n/ta-tamil99.mim", "m17n/hi-itrans.mim", "m17n/hi-inscript2.mim"]
        for missing in (None, *names):
            with self.subTest(missing=missing):
                shutil.rmtree(self.root)
                for name in names:
                    self.path("usr/share/" + name).parent.mkdir(parents=True, exist_ok=True)
                    if name != missing:
                        self.path("usr/share/" + name).touch()
                self.assertEqual(self.run_step(step("try typing ")), 0, self.said)
                self.assertEqual(list(self.out()), ["typing"] if missing else [])

    def test_fedoras_own_default_apps_stay(self):
        """Should Fedora ship /etc/xdg/mimeapps.list one day, it is not lost and does not stop the build."""
        text = step("Default Applications").replace("/tmp/mimeapps", f"{self.tmp}/mimeapps")
        for theirs in ("", "[Default Applications]\ntext/plain=kate.desktop\napplication/x-msi=wine.desktop\n[Added Associations]\na/b=c.desktop\n"):
            with self.subTest(theirs=bool(theirs)):
                file = self.path("etc/xdg/mimeapps.list")
                file.parent.mkdir(parents=True, exist_ok=True)
                file.unlink(missing_ok=True)
                if theirs:
                    file.write_text(theirs)
                self.assertEqual(self.run_step(text), 0, self.said)
                lines = file.read_text().splitlines()
                self.assertEqual(lines.count("[Default Applications]"), 1)
                self.assertIn("application/x-msi=org.nizho.windows-app.desktop", lines)
                self.assertEqual("text/plain=kate.desktop" in lines, bool(theirs))
                self.assertNotIn("application/x-msi=wine.desktop", lines)


class BuilderStages(Image):
    """`nizho-part make`, as the builder stages use it, with a pretend compiler."""

    def make(self, script, **env):
        out = self.dir / "out"
        source = self.dir / "main.cpp"
        source.write_text("int main() {}\n")
        code = self.run_step(f"sh /tmp/part/nizho-part make wheel {out} {source} -- sh -ec '{script}'", **env)
        return code, sorted(str(p.relative_to(out)) for p in out.rglob("*") if p.is_file()), source.read_text()

    def test_a_program_that_compiles(self):
        code, files, _ = self.make(f"mkdir -p {self.dir}/out/usr/bin; echo x > {self.dir}/out/usr/bin/nizho-wheel")
        self.assertEqual((code, files), (0, ["usr/bin/nizho-wheel"]), self.said)

    def test_one_that_does_not_leaves_only_the_note(self):
        code, files, _ = self.make(f"mkdir -p {self.dir}/out/usr/bin; echo half > {self.dir}/out/usr/bin/nizho-wheel; echo main.cpp:3: error: no member named rename >&2; exit 1")
        self.assertEqual((code, files), (0, ["usr/share/nizho/left-out/wheel"]), self.said)
        self.assertIn("no member named rename", self.said)
        self.assertEqual(self.said.count("try 2 of 2"), 1, "tried twice")

    def test_a_full_memory_the_first_time_does_not_lose_the_part(self):
        code, files, _ = self.make(f"[ -e {self.dir}/once ] || {{ : > {self.dir}/once; kill -9 $$; }}; mkdir -p {self.dir}/out/usr/bin; echo x > {self.dir}/out/usr/bin/nizho-wheel")
        self.assertEqual((code, files), (0, ["usr/bin/nizho-wheel"]), self.said)

    def test_the_switch_spoils_the_source(self):
        code, files, source = self.make(f"grep -q spoiled {self.dir}/main.cpp && echo error: spoiled && exit 1; exit 0", NIZHO_BREAK="other wheel")
        self.assertEqual((code, files), (0, ["usr/share/nizho/left-out/wheel"]), self.said)
        self.assertIn("#error", source)

    def test_a_step_that_makes_nothing_is_our_mistake_and_stops(self):
        self.assertNotEqual(self.make("true")[0], 0)

    def test_an_unknown_part_stops(self):
        self.assertNotEqual(self.run_step("sh /tmp/part/nizho-part try nonsense -- true"), 0)

    def test_every_program_goes_through_it(self):
        for part, stage in (("dock", "dock-builder"), ("wheel", "wheel-builder"), ("edit-window", "wheel-builder"),
                            ("paste-program", "wheel-builder"), ("swipes", "gestures-builder")):
            text = TEXT[TEXT.index(f" AS {stage}\n"):].split("\nFROM ")[0]
            made = steps(text, f"nizho-part make {part} ")
            self.assertEqual(len(made), 1, part)
            self.assertLess(text.index("ARG NIZHO_BREAK="), text.index(f"make {part} "))
            for source in re.findall(r"make \S+ \S+ (/\S+)", made[0]):
                self.assertTrue(source.startswith("/build"), source)
        # The dock's source: downloaded and its signature checked where a failure stops the build.
        self.assertEqual(steps(TEXT, "build-rpm.sh fetch"), ["sh /build/build-rpm.sh fetch"])


class WholeImage(Image):
    """Every file the Containerfile copies, with each part left out in turn: nothing may point to it."""
    PROGRAMS = {"wheel": "usr/bin/nizho-wheel", "edit-window": "usr/bin/nizho-edit", "paste-program": "usr/libexec/nizho-paste",
                "swipes": KWIN + "/nizho-gestures.so"}

    @classmethod
    def setUpClass(cls):
        cls.whole = Path(tempfile.mkdtemp(prefix="nizho-whole-"))
        cls.addClassCleanup(shutil.rmtree, cls.whole)
        copy = module(ROOT / "scripts/copy-map.py")
        for sources, dest in copy.copy_lines(ROOT):
            if not re.match(r"/(usr|etc)/", dest):
                continue
            for pattern in sources:
                for source in ROOT.glob(pattern.rstrip("/")):
                    to = cls.whole / dest.lstrip("/")
                    if source.is_dir():
                        shutil.copytree(source, to, dirs_exist_ok=True)
                    else:
                        to = to / source.name if dest.endswith("/") or len(sources) > 1 else to
                        to.parent.mkdir(parents=True, exist_ok=True)
                        shutil.copy2(source, to)
        # The programs that other stages build.
        for name in re.findall(r"^COPY --from=\S+ \S+ +/(usr/(?:bin|libexec)/\S+)$", TEXT, re.M) + list(cls.PROGRAMS.values()):
            (cls.whole / name).parent.mkdir(parents=True, exist_ok=True)
            (cls.whole / name).touch()
        wants = cls.whole / "etc/systemd/user/graphical-session.target.wants"
        wants.mkdir(parents=True)
        for unit in (cls.whole / "usr/lib/systemd/user").glob("nizho-*.service"):
            (wants / unit.name).symlink_to(f"/usr/lib/systemd/user/{unit.name}")
        (cls.whole / MOVING / "contents/ui").mkdir(parents=True)
        (cls.whole / MOVING / "contents/ui/main.qml").write_text("return automaticLocationProvider.item ? automaticLocationProvider.item.y : z;\n")
        (cls.whole / "packages").mkdir()
        for package, names in cls.FCITX.items():
            (cls.whole / "packages" / package).write_text("\n".join(names) + "\n")
            for name in names:
                (cls.whole / name).parent.mkdir(parents=True, exist_ok=True)
                (cls.whole / name).touch()

    # Fedora's typing program, by package: what starts it.
    FCITX = {"fcitx5": ["usr/bin/fcitx5", "usr/bin/fcitx5-remote", "usr/libexec/fcitx5-wayland-launcher"], "fcitx5-m17n": ["usr/lib64/fcitx5/libm17n.so"],
             "fcitx5-data": ["usr/share/applications/fcitx5-wayland-launcher.desktop", "usr/share/applications/org.fcitx.Fcitx5.desktop",
                             "usr/share/dbus-1/services/org.fcitx.Fcitx5.service"]}
    RPM = """[ -z "$REFUSE" ] || [ "$1" != -e ] || { echo "error: Failed dependencies" >&2; exit 1; }
case $1 in
-qa) [ "$4" = 'fcitx*' ] || exit 9; ls "$NIZHO_ROOT/packages" ;;
-e) shift; for p; do (cd "$NIZHO_ROOT" && xargs rm < "packages/$p") && rm "$NIZHO_ROOT/packages/$p" || exit 1; done ;;
*) exit 9 ;;
esac"""

    def image(self):
        shutil.rmtree(self.root)
        shutil.copytree(self.whole, self.root, symlinks=True)
        self.fake("rpm", self.RPM)

    def pointing_to_nothing(self):
        """Menu entries, autostarts, services and links of ours whose program or unit is not in the image."""
        lost = []
        files = [p for d in ("usr/share/applications", "usr/share/kio", "etc/xdg", "usr/lib/systemd", "usr/share/dbus-1") for p in (self.root / d).rglob("*")]
        for file in files:
            if not file.is_file() or file.suffix not in (".desktop", ".service", ".timer", ".conf"):
                continue
            for line in file.read_text(errors="replace").splitlines():
                m = re.match(r"(?:Exec|TryExec|ExecStart|ExecStartPre|ExecStartPost|ExecCondition|ExecStop)=[-+!@:]*(\S+)", line)
                name = m and m.group(1).strip('"')
                if not name or not re.match(r"(/usr/(bin|libexec)/)?nizho", name):
                    continue
                places = [name.lstrip("/")] if name.startswith("/") else [f"usr/bin/{name}", f"usr/libexec/{name}"]
                if not any((self.root / p).exists() or (self.root / p).is_symlink() for p in places):
                    lost.append(f"{file.relative_to(self.root)}: {name}")
        for link in (self.root / "etc/systemd").rglob("*"):
            if link.is_symlink() and not (self.root / os.readlink(link).lstrip("/")).exists():
                lost.append(f"{link.relative_to(self.root)}: {os.readlink(link)}")
        return sorted(lost)

    def leave_out(self, *parts):
        self.image()
        for part in parts:
            if part in self.PROGRAMS:
                (self.root / self.PROGRAMS[part]).unlink()     # as its builder stage leaves it
            self.assertEqual(self.run_step(f"sh /tmp/part/nizho-part out {part} error: it does not fit"), 0, self.said)
        self.assertEqual(self.run_step(step("nizho-part finish")), 0, self.said)
        self.assertFalse((self.root / "usr/share/nizho/left-out").exists())
        return (self.root / "usr/share/nizho/left-out.tsv").read_text()

    def test_the_whole_image_points_to_nothing_missing(self):
        self.assertEqual(self.leave_out(), "")
        self.assertEqual(self.pointing_to_nothing(), [])
        self.assertEqual(snapshot(self.whole), {k: v for k, v in snapshot(self.root).items() if k != "usr/share/nizho/left-out.tsv"}, "nothing is taken away")

    def test_each_part_left_out(self):
        for part in PARTS:
            with self.subTest(part=part):
                self.assertEqual(self.leave_out(part), "\t".join([part, *PARTS[part], "error: it does not fit"]) + "\n")
                self.assertEqual(self.pointing_to_nothing(), [])
                self.assertTrue((self.root / "usr/share/nizho/left-out.tsv").stat().st_mode & 0o004)

    def test_all_parts_at_once(self):
        self.assertEqual([l.split("\t")[0] for l in self.leave_out(*PARTS).splitlines()], list(PARTS))
        self.assertEqual(self.pointing_to_nothing(), [])

    def test_nothing_that_may_press_keys_stays_without_a_use(self):
        for part in ("clipboard-paste", "paste-program"):
            self.leave_out(part)
            for name in ("usr/libexec/nizho-paste", "usr/share/applications/org.nizho.paste.desktop"):
                self.assertTrue((self.whole / name).exists())
                self.assertFalse((self.root / name).exists(), f"{part}: {name}")

    def typing_program(self):
        return [n for names in self.FCITX.values() for n in names if (self.root / n).exists()]

    def test_without_typing_the_typing_program_is_gone_too(self):
        """KWin starts fcitx5 for an account that chose typing earlier, whether nizho-typing is there or not."""
        self.leave_out("typing")
        self.assertEqual(self.typing_program(), [])
        self.assertFalse((self.root / "usr/bin/nizho-typing").exists())
        self.leave_out("wheel")
        self.assertEqual(len(self.typing_program()), sum(map(len, self.FCITX.values())))

    def test_a_typing_program_that_cannot_go_stops_the_build(self):
        self.image()
        self.assertEqual(self.run_step("sh /tmp/part/nizho-part out typing x"), 0, self.said)
        self.assertNotEqual(self.run_step(step("nizho-part finish"), REFUSE="1"), 0)
        self.assertIn("could not take typing away", self.said)
        # A package with another name brings it.
        self.image()
        (self.root / "packages/fcitx5-data").unlink()
        self.assertEqual(self.run_step("sh /tmp/part/nizho-part out typing x"), 0, self.said)
        self.assertNotEqual(self.run_step(step("nizho-part finish")), 0)
        self.assertIn("still there: ", self.said)

    def test_the_right_click_menu_without_the_edit_window(self):
        self.leave_out("edit-window")
        menus = self.root / "usr/share/kio/servicemenus"
        self.assertEqual([p.name for p in menus.iterdir() if "nizho-edit " in p.read_text()], [])
        image = (menus / "nizho-edit-image.desktop").read_text()
        self.assertIn("\nActions=left;right;\n", image)
        self.assertEqual(image.count("[Desktop Action "), 2)
        self.assertFalse((menus / "nizho-edit-media.desktop").exists(), "it had nothing else")
        self.assertTrue((menus / "nizho-edit-media-join.desktop").exists())


class Lists(unittest.TestCase):
    def test_every_part_is_used_named_and_has_its_steps(self):
        used = set(re.findall(r"nizho-part (?:try|make|out) ([a-z-]+)", TEXT))
        self.assertEqual(used, set(PARTS))
        steps_for = set(re.findall(r"[a-z-]+", " ".join(re.findall(r"(?m)^([a-z| -]+)\)", (BUILD / "leave-out.sh").read_text()))))
        self.assertEqual(steps_for, set(PARTS))

    def test_the_words_are_plain(self):
        for part, fields in PARTS.items():
            self.assertEqual(len(fields), 2, part)
            name, instead = fields
            self.assertTrue(instead.endswith(".") and not name.endswith("."), part)
            self.assertNotRegex(name + instead, r"(?i)\u2014|secure|safe|protect|anonym|verif|patch|build|image|plugin|compile")

    def test_the_last_steps_come_last(self):
        at = FINAL.index("nizho-part finish")
        for later in re.findall(r"(?m)^(COPY|ADD) ", FINAL[at:]):
            self.fail("a file comes into the image after nizho-part finish")
        self.assertNotIn("nizho-part try", FINAL[at:])

    def test_what_must_stop_the_build_does_not_go_through_it(self):
        for words in ("flathub.sha256", "build-rpm.sh fetch", '"sigstoreSigned", "keyPath"', "DefaultZone=nizho", "mv /usr/bin/firefox /usr/bin/firefox-unwrapped",
                      "10-nizho-no-auto-reboot.conf", "/usr/libexec/nizho-update-gate", "01_repository_dns_check.sh", "disable rpm-ostree-countme.timer",
                      "kdeconnect.daemon.desktop", "enable nizhod.service"):
            found = steps(TEXT, words)
            self.assertTrue(found, words)
            for run in found:
                self.assertNotIn("nizho-part", run, words)
        # What keeps the typing program out of the administrator password window, from the moment it is in the tree.
        typing = steps(TEXT, "polkit-kde-authentication-agent-1")
        self.assertEqual(len(typing), (ROOT / "system/nizho-polkit-agent-env").exists())
        self.assertFalse([run for run in typing if "nizho-part" in run or "||" in run])
        # Only the Image workflow can spoil parts, and only on test branches (test-left-out-issues.py).
        self.assertEqual([w.name for w in (ROOT / ".github/workflows").glob("*.yml") if "NIZHO_BREAK" in w.read_text()], ["image.yml"])
        self.assertNotIn("NIZHO_BREAK=", TEXT.replace("ARG NIZHO_BREAK=\n", "").replace("NIZHO_BREAK spoils", ""), "nothing is spoiled unless asked for")


if __name__ == "__main__":
    unittest.main()
