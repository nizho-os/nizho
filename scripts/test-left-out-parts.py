#!/usr/bin/env python3
"""No part of ours may stop an update: when it does not fit, the image gets KDE's or Fedora's own part, whole.

    python3 -I scripts/test-left-out-parts.py
    NIZHO_FEDORA=DIR python3 scripts/test-left-out-parts.py      the same on Fedora's real files

Runs the build steps of the Containerfile on a pretend image in a temporary folder. For each part: with files that
fit it goes in; with files that somebody changed the step still goes on, Fedora's files are byte for byte what they
were, the note is written, and after the last step nothing in the image points to what is missing. DIR holds unpacked
Fedora packages (usr/, etc/): plasma-workspace, plasma-desktop's lock screen, plasma-wallpapers-dynamic, plasma-nm,
plasma-pa, powerdevil, kscreen, libplasma, bluez-qt, kirigami, kitemmodels. Without it, small stand-ins are used.
"""
import importlib.util
import json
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
PICTURE = "usr/share/plasma/wallpapers/org.kde.image"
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
                if folder == LOCK:
                    for name in ("etc/pam.d/kde", "usr/libexec/kscreenlocker_greet"):
                        (self.root / name).parent.mkdir(parents=True)
                        shutil.copy2(Path(REAL) / name, self.root / name)
                continue
            to.mkdir(parents=True)
            if folder == LOCK:
                patch = module(ROOT / "desktop/lockscreen/nizho-lockscreen-patch.py")
                for name, edits in patch.FILES.items():
                    (to / name).write_text("\n".join([old for old, _ in edits] + patch.NEEDS.get(name, [])))
                (to / "config.xml").write_text("<kcfg/>\n")
                for name, text in (("etc/pam.d/kde", patch.PASSWORD), ("usr/libexec/kscreenlocker_greet", "\0kde\0")):
                    (self.root / name).parent.mkdir(parents=True)
                    (self.root / name).write_text(text)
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
                reveal = module(ROOT / "desktop/wallpapers/reveal/patch-reveal.py").PATCHES
                for name, changes in scope["PATCHES"].items():
                    (to / "contents/ui" / name).write_text("".join(old for old, _ in changes) + (reveal["ui/main.qml"][0][0] if name == "main.qml" else ""))
                (to / "contents/config/main.xml").write_text(
                    '<kcfg xmlns="http://www.kde.org/standards/kcfg/1.0">\n  <group name="General">\n    <entry name="AutoDetectLocation" type="Bool">\n'
                    '      <default>true</default>\n    </entry>\n  </group>\n</kcfg>\n')
                with (to / "contents/ui/main.qml").open("a") as f:
                    f.write(module(ROOT / "desktop/first-picture/patch-shown.py").PLUGINS["com.github.zzag.dynamic"][0])
            elif folder == PICTURE:
                (to / "contents/ui").mkdir(parents=True)
                (to / "contents/ui/main.qml").write_text("Item {\n" + module(ROOT / "desktop/first-picture/patch-shown.py").PLUGINS["org.kde.image"][0] + "    }\n}\n")

    def path(self, name):
        return self.root / name

    def run_step(self, text, **env):
        places = {"/tmp/part": self.repo / "system/build", "/tmp/lockscreen": self.repo / "desktop/lockscreen", "/tmp/patch-popup.sh": self.repo / "desktop/clipboard/patch-popup.sh",
                  "/tmp/patch-location.py": self.tmp / "patch-location.py", "/tmp/reveal": self.tmp / "reveal", "/tmp/nizho-ribbon.avif": self.tmp / "nizho-ribbon.avif",
                  "/tmp/emerald-waves.avif": self.tmp / "emerald-waves.avif", "/tmp/first-picture": self.tmp / "first-picture", "/tmp/make-qml-cache.sh": self.repo / "scripts/make-qml-cache.sh",
                  "/tmp/check-plasma-api.py": self.tmp / "check-plasma-api.py", "/tmp/dot": self.repo / "desktop/plasma-dot-common",
                  "/tmp/dock": self.tmp / "dock", "/tmp/paste": self.tmp / "paste", "/tmp/lock-wait": self.tmp / "lock-wait", "/tmp/kwin": self.tmp / "kwin"}
        for name in sorted(places, key=len, reverse=True):
            text = re.sub(re.escape(name) + r"(?![\w-])", f"\0{places[name]}", text)
        text = re.sub(r"(?<![\w.}/$\0])/(usr|etc)/", lambda m: f"{self.root}/{m.group(1)}/", text).replace("\0", "")
        text = text.replace("$id/. /;", f"$id/. {self.root}/;")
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
            if p.suffix in (".qml", ".xml", ".conf", ".desktop") or p.name in ("qmldir", "wpa_supplicant"):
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
                self.path("usr/lib64/security").mkdir(parents=True, exist_ok=True)
                if way == "changed":
                    self.change(folder)
                before = snapshot(self.root / folder)
                more = {**env, "NIZHO_BREAK": part} if way == "switch" else env
                self.assertEqual(self.run_step(text, **more), 0, self.said)
                self.assertEqual(list(self.out()), [part], self.said)
                self.assertTrue(self.out()[part])
                self.assertIn(f"::warning::left out of this image: {part}", self.said)
                self.assertEqual(snapshot(self.root / folder), before, "KDE's part is whole")


class FedoraApps(Image):
    WORDS = "make-fedora-apps.py install"

    def setUp(self):
        super().setUp()
        (self.tmp / "apps/icons").mkdir(parents=True)
        self.fake("rpm", "seq -f p%g 1200")

    def go(self, count):
        apps = [{"id": f"a{i}", "name": f"A{i}", "package": f"a{i}", "menu": f"a{i}", "kind": "container", "icon": None} for i in range(count)]
        (self.tmp / "apps/apps.json").write_text(json.dumps({"format": 1, "release": "44", "apps": apps}))
        text = step(self.WORDS).replace("/tmp/apps", str(self.tmp / "apps")).replace("/tmp/make-fedora-apps.py", str(self.repo / "scripts/make-fedora-apps.py"))
        self.assertEqual(self.run_step(text), 0, self.said)

    def test_the_list_goes_in(self):
        self.go(300)
        self.assertEqual(self.out(), {})
        self.assertTrue(self.path("usr/share/nizho/fedora-apps/apps.json").is_file())

    def test_a_list_that_is_too_short_is_left_out(self):
        self.go(3)
        self.assertIn("only 3 apps are left", self.out()["fedora-apps"])
        self.assertFalse(self.path("usr/share/nizho/fedora-apps").exists())

    def test_no_list_from_the_builder(self):
        notes = self.tmp / "apps/usr/share/nizho/left-out"
        notes.mkdir(parents=True)
        (notes / "fedora-apps").write_text("error: Fedora's list is away\n")
        self.go(300)
        self.assertEqual(self.out(), {"fedora-apps": "error: Fedora's list is away"})
        self.assertFalse(self.path("usr/share/nizho/fedora-apps").exists())


class KdesFiles(Image):
    WAIT = "usr/lib64/security/pam_nizho_lock_wait.so"

    def lock_wait(self):
        """As the builder stage leaves it."""
        (self.tmp / "lock-wait" / self.WAIT).parent.mkdir(parents=True)
        subprocess.run(["gcc", "-shared", "-fPIC", "-xc", "-o", self.tmp / "lock-wait" / self.WAIT, "-"], input="int pam_sm_authenticate(void) { return 0; }", text=True, check=True)

    def test_lock_screen(self):
        self.lock_wait()
        self.fedora(LOCK)
        (self.path(self.WAIT).parent).mkdir(parents=True)
        text = step("nizho-lockscreen-patch.py")
        self.assertEqual(self.run_step(text), 0, self.said)
        self.assertEqual(self.out(), {})
        self.assertTrue(self.path(self.WAIT).stat().st_mode & 0o005)
        self.assertEqual(self.path("etc/pam.d/kde").read_text().count("pam_nizho_lock_wait.so"), 2)
        shutil.rmtree(self.root)
        self.fedora(LOCK)
        (self.path(self.WAIT).parent).mkdir(parents=True)
        pam = self.path("etc/pam.d/kde").read_text()
        self.fits_or_is_left_out("lockscreen", "nizho-lockscreen-patch.py", LOCK, (LOCK + "/MainBlock.qml", "nizhoPassword.onlyWakes"))
        for own in ("NizhoPassword.qml", "NizhoClock.qml", "NizhoWait.qml"):
            self.assertFalse(self.path(LOCK + "/" + own).exists())
        self.assertFalse(self.path(self.WAIT).exists())
        self.assertEqual(self.path("etc/pam.d/kde").read_text(), pam)

    def test_without_the_wait_or_with_another_pam_file_it_is_kdes_lock_screen(self):
        """Never a lock screen that shows a wait nobody serves, nor PAM lines without the module."""
        self.lock_wait()
        for way in ("not built", "another PAM file", "stopped after the last file"):
            with self.subTest(way=way):
                shutil.rmtree(self.root)
                self.fedora(LOCK)
                (self.path(self.WAIT).parent).mkdir(parents=True)
                if way == "not built":
                    shutil.rmtree(self.tmp / "lock-wait/usr/lib64")
                    note = self.tmp / "lock-wait/usr/share/nizho/left-out/lockscreen"
                    note.parent.mkdir(parents=True)
                    note.write_text("error: x\n")
                else:
                    shutil.rmtree(self.tmp / "lock-wait/usr")
                    self.lock_wait()
                    if way == "another PAM file":
                        self.path("etc/pam.d/kde").write_text("auth include something-new\n")
                    else:
                        self.fake("python3", 'case "$*" in *nizho-lockscreen-patch.py*) /usr/bin/python3 "$@"; exit 1 ;; esac; exec /usr/bin/python3 "$@"')
                before = snapshot(self.root)
                self.assertEqual(self.run_step(step("nizho-lockscreen-patch.py")), 0, self.said)
                self.assertEqual(list(self.out()), ["lockscreen"], self.said)
                if way == "not built":
                    self.assertEqual(self.out()["lockscreen"], "error: x", "the compiler's reason stays")
                self.assertEqual({k: v for k, v in snapshot(self.root).items() if "left-out" not in k}, before)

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
        shutil.copytree(ROOT / "desktop/wallpapers/reveal", self.tmp / "reveal", dirs_exist_ok=True)
        shutil.copytree(ROOT / "desktop/first-picture", self.tmp / "first-picture", dirs_exist_ok=True)
        shutil.copytree(ROOT / "desktop/first-picture/pictures", self.path("usr/share/nizho/first"), dirs_exist_ok=True)
        for name in ("usr/libexec/nizho-first-picture", "usr/lib/systemd/user/nizho-first-picture.service"):
            self.path(name).parent.mkdir(parents=True, exist_ok=True)
            self.path(name).write_text("x")
        for name in ("nizho-ribbon.avif", "emerald-waves.avif"):
            (self.tmp / name).write_text("x")
        if not self.path(PICTURE).exists():
            self.fedora(PICTURE)
        wants = self.path("etc/systemd/user/plasma-kwin_wayland.service.wants")
        self.fake("systemctl", f"mkdir -p {wants}; ln -s /usr/lib/systemd/user/$3 {wants}/$3")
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
        self.assertIn("NizhoReveal", self.path(MOVING + "/contents/config/main.xml").read_text())
        self.assertRegex(self.path(MOVING + "/contents/config/main.xml").read_text(), r'(?s)AutoDetectLocation".*?<default>false<')
        for plugin in (MOVING, PICTURE):
            self.assertIn("nizhoShown", self.path(plugin + "/contents/ui/main.qml").read_text())
        self.finish()
        self.assertTrue(self.path("usr/libexec/nizho-first-picture").exists())
        self.assertTrue(self.path(MOVING).is_dir())

    def never_unpatched(self):
        self.assertEqual(list(self.out()), ["moving-wallpaper"], self.said)
        self.finish()
        self.assertFalse(self.path(MOVING).exists(), "the plugin as it comes asks the location service")
        self.assertFalse(self.path("usr/share/wallpapers/Nizho-Ribbon").exists())
        stills = [p.name for p in self.path("usr/share/wallpapers").iterdir()]
        self.assertEqual(len(stills), 6, "the still pictures are there")
        # The first picture is then the still one; the ready-made ones would show the Ribbon in a new account.
        self.assertFalse(self.path("usr/share/nizho/first").exists())
        self.assertIn("nizhoShown", self.path(PICTURE + "/contents/ui/main.qml").read_text())
        self.assertTrue(self.path("usr/libexec/nizho-first-picture").exists())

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

    def test_without_the_opening_the_wallpaper_still_moves(self):
        self.fedora(MOVING)
        self.assertEqual(self.wallpaper(NIZHO_BREAK="wallpaper-opening"), 0, self.said)
        self.assertEqual(list(self.out()), ["wallpaper-opening"])
        self.assertFalse(self.path(MOVING + "/contents/ui/nizho/NizhoRevealOverlay.qml").exists())
        for name in ("ui/main.qml", "config/main.xml"):
            self.assertNotIn("nizhoreveal", self.path(f"{MOVING}/contents/{name}").read_text().lower())
        # ... and it is the one that does not ask for the place.
        self.assertIn("Loader {\n        id: automaticLocationProvider", self.path(MOVING + "/contents/ui/main.qml").read_text())
        self.assertIn("emerald-waves.avif", self.path(MOVING + "/contents/ui/main.qml").read_text(), "the dark look keeps its picture")
        self.finish()
        self.assertTrue(self.path(MOVING).is_dir())
        # Nothing unfolds it, so the first picture shows the Ribbon as it stays.
        folded = list(self.path("usr/share/nizho/first").rglob("*-rest.jpg"))
        self.assertTrue(folded)
        for p in folded:
            self.assertEqual(p.read_bytes(), p.with_name(p.name.replace("-rest", "")).read_bytes())

    def test_without_the_first_picture_the_wallpapers_are_as_they_were(self):
        for way in ("changed", "switch", "program"):
            with self.subTest(way=way):
                shutil.rmtree(self.root)
                self.fedora(MOVING, PICTURE)
                env = {"NIZHO_BREAK": "first-picture"} if way == "switch" else {}
                if way == "changed":
                    main = self.path(PICTURE + "/contents/ui/main.qml")
                    main.write_text(main.read_text().replace("onDestruction", "onDone"))
                if way == "program":
                    note = self.path("usr/share/nizho/left-out/first-picture")
                    note.parent.mkdir(parents=True)
                    note.write_text("error: x\n")
                before = snapshot(self.path(PICTURE))
                self.assertEqual(self.wallpaper(**env), 0, self.said)
                self.assertEqual(list(self.out()), ["first-picture"], self.said)
                self.assertEqual(snapshot(self.path(PICTURE)), before)
                self.assertIn("NizhoReveal", self.path(MOVING + "/contents/config/main.xml").read_text())
                self.assertNotIn("nizhoShown", self.path(MOVING + "/contents/ui/main.qml").read_text())
                self.finish()
                left = [str(p.relative_to(self.root)) for p in self.root.rglob("*") if "first" in p.name]
                self.assertEqual(left, [], "no program, pictures, service or link")

    def test_music_titles_on_the_lock_screen_still_stop_the_build(self):
        """The user decides this one: without KDE's setting there is no image."""
        if not REAL:
            self.fedora(LOCK)
            self.path(LOCK + "/config.xml").write_text('<entry name="showMediaControls" type="Bool">\n')
            ui = self.path(LOCK + "/LockScreenUi.qml")
            ui.write_text(ui.read_text() + "\n  active: config.showMediaControls\n")
        else:
            self.fedora(LOCK)
        text = step('entry name="showMediaControls"')
        self.assertNotIn("nizho-part", text)
        self.assertEqual(self.run_step(text), 0, self.said)
        config = self.path(LOCK + "/config.xml")
        config.write_text(config.read_text().replace("showMediaControls", "showPlayer"))
        self.assertNotEqual(self.run_step(text), 0)


class KdesModules(Image):
    """What the menu, the desktop widgets and the Dot widgets read of Plasma's."""

    def setUp(self):
        super().setUp()
        shutil.copy(ROOT / "scripts/check-plasma-api.py", self.tmp)
        api = module(ROOT / "scripts/check-plasma-api.py")
        self.backends = {"top-bar-menu": ("org.nizho.quicksettings/contents/ui/backend", ROOT / "desktop/plasma-quicksettings", "usr/share/plasma/plasmoids/org.nizho.quicksettings"),
                         "desktop-widgets": ("qml/org/nizho/widgets &&", ROOT / "desktop/plasma-widgets-common", "usr/lib64/qt6/qml/org/nizho/widgets")}
        self.api = api

    def modules(self, backend):
        """Fedora's modules, or stand-ins with every name the lists ask for."""
        if REAL:
            shutil.copytree(Path(REAL) / "usr/lib64", self.root / "usr/lib64", symlinks=True, dirs_exist_ok=True)
        wanted, roles, strings, _, _ = self.api.read_lists(backend)
        missing = {re.search(r"(org\.[\w.]+)", problem).group(1) for problem in self.api.check(self.root / "usr/lib64/qt6/qml", backend)[1]}
        for uri in missing:
            types, words = {}, set()
            for _, module_uri, kind, names in wanted + roles:
                if module_uri == uri:
                    types.setdefault(kind, set()).update(names)
            for _, module_uri, names in strings:
                if module_uri == uri:
                    words.update(names)
            d = self.root / "usr/lib64/qt6/qml" / Path(*uri.split("."))
            shutil.rmtree(d, ignore_errors=True)
            d.mkdir(parents=True)
            (d / "qmldir").write_text(f"module {uri}\nplugin standin\n")
            (d / "libstandin.so").write_bytes(b"\0" + b"\0".join(n.encode() for n in sorted(words)) + b"\0")
            (d / "x.qmltypes").write_text("".join(
                'Component { name: "%s"; exports: ["%s/%s 1.0"]\n Enum { name: "E"; values: [%s] } }\n' % (t, uri, t, ", ".join(f'"{n}"' for n in sorted(names)))
                for t, names in types.items()))

    def test_a_renamed_name_leaves_the_part_out(self):
        for part, (words, source, to) in self.backends.items():
            with self.subTest(part=part):
                shutil.rmtree(self.root)
                shutil.copytree(source, self.root / to)
                self.modules(self.root / to / "contents/ui/backend" if part == "top-bar-menu" else self.root / to)
                shutil.copy(ROOT / "scripts/check-plasma-api.py", self.tmp)
                self.assertEqual(self.run_step(step(words)), 0, self.said)
                self.assertEqual(self.out(), {}, self.said)
                # Plasma no longer has its battery module.
                battery = self.root / "usr/lib64/qt6/qml/org/kde/plasma/private/battery"
                self.assertTrue(battery.is_dir())
                shutil.rmtree(battery)
                shutil.copy(ROOT / "scripts/check-plasma-api.py", self.tmp)
                self.assertEqual(self.run_step(step(words)), 0, self.said)
                self.assertEqual(sorted(self.out()), sorted([part] + (["dot-widgets"] if part == "desktop-widgets" else [])), self.said)
                self.assertIn("battery", self.out()[part])

    def test_the_dot_widgets(self):
        common = ROOT / "desktop/plasma-dot-common"
        qml = self.root / "usr/lib64/qt6/qml"
        if REAL:
            shutil.copytree(Path(REAL) / "usr/lib64/qt6/qml", qml, symlinks=True)
        for m in (common / "IMPORTS").read_text().split():
            (qml / m).mkdir(parents=True, exist_ok=True)
            (qml / m / "qmldir").touch()
        if not REAL:
            for line in (common / "QMLTYPES").read_text().splitlines():
                path, *names = line.split()
                with (qml / path / "x.qmltypes").open("a") as f:
                    f.write("".join(f'name: "{n}"\n' for n in names))
        service = self.root / "usr/share/dbus-1/services/org.kde.kscreen.osdService.service"
        service.parent.mkdir(parents=True)
        service.write_text("x")
        text = step("check-dot-imports").replace("/tmp/dot/QMLTYPES", f"/tmp/dot/QMLTYPES {self.root}")
        self.assertEqual(self.run_step(text), 0, self.said)
        self.assertEqual(self.out(), {}, self.said)
        types = next((qml / "org/kde/plasma/private/mpris").glob("*.qmltypes"))
        types.write_text(types.read_text().replace('"currentPlayer"', '"playerNow"'))
        self.assertEqual(self.run_step(text), 0, self.said)
        self.assertIn("has no member currentPlayer", self.out()["dot-widgets"])


class OtherPrograms(Image):
    def test_kwin_plugins_for_another_kwin_are_left_out(self):
        for part, name in (("swipes", "nizho-gestures.so"), ("crest-edge", "nizho-crest-edge.so")):
            (self.tmp / "kwin/out" / part / KWIN).mkdir(parents=True)
            (self.tmp / "kwin/out" / part / KWIN / name).write_text("x")
        (self.tmp / "kwin/kwin-version").write_text("6.8.4-3.fc44")
        text = step("for id in swipes crest-edge")
        self.fake("rpm", "printf 6.8.4-3.fc44")
        self.assertEqual(self.run_step(text), 0, self.said)
        self.assertEqual(self.out(), {})
        self.assertEqual(len(list(self.path(KWIN).iterdir())), 2)
        shutil.rmtree(self.root)
        self.root.mkdir()
        self.fake("rpm", "printf 6.8.5-1.fc44")
        self.assertEqual(self.run_step(text), 0, self.said)
        self.assertEqual(sorted(self.out()), ["crest-edge", "swipes"])
        self.assertFalse(self.path(KWIN).exists())

    def dock(self, ours_installs):
        (self.tmp / "dock").mkdir()
        (self.tmp / "dock/crystal-dock-2.16.0-1.nizho9.fc44.x86_64.rpm").touch()
        (self.root / "usr/bin").mkdir(parents=True)
        put = f"echo $last > {self.root}/usr/bin/crystal-dock; chmod 755 {self.root}/usr/bin/crystal-dock"
        no = 'echo "Error: nothing provides libLayerShellQtInterface.so.6" >&2; exit 1'
        self.fake("rpm", f"[ -e {self.root}/usr/bin/crystal-dock ]")
        self.fake("dnf", f"for last; do :; done\ncase $last in crystal-dock) {put} ;; */crystal-dock*.rpm) {put if ours_installs else no} ;; esac")
        self.assertEqual(self.run_step(step("|| dnf install --setopt=keepcache=True -y -q crystal-dock")), 0, self.said)
        return self.path("usr/bin/crystal-dock").read_text().strip()

    def test_our_dock(self):
        self.assertIn("nizho9", self.dock(True))
        self.assertEqual(self.out(), {})

    def test_fedoras_dock_when_ours_does_not_install(self):
        self.assertEqual(self.dock(False), "crystal-dock")
        self.assertIn("nothing provides", self.out()["dock"])

    def test_no_dock_at_all_stops_the_build(self):
        (self.tmp / "dock").mkdir()
        (self.root / "usr/bin").mkdir(parents=True)
        self.fake("rpm", "exit 1")
        self.fake("dnf", "case $* in *crystal-dock*) exit 1 ;; esac")
        self.assertNotEqual(self.run_step(step("|| dnf install --setopt=keepcache=True -y -q crystal-dock")), 0)


class CompiledDesktop(Image):
    """The compiled form of the desktop's QML needs a tool of the same Qt; without it Qt does it at the first use."""

    def tool(self, version, makes=True):
        gen = self.tmp / "kwin/usr/lib64/qt6/libexec/qmlcachegen"
        gen.parent.mkdir(parents=True, exist_ok=True)
        gen.write_text(f'#!/bin/sh\n[ "$1" != --version ] || {{ echo qmlcachegen {version}; exit; }}\n' + ('echo c > "$3"\n' if makes else "exit 1\n"))
        gen.chmod(0o755)
        return gen

    def build(self, **env):
        shutil.rmtree(self.root)
        qml = self.path("usr/share/plasma/plasmoids/x/contents/ui/main.qml")
        qml.parent.mkdir(parents=True)
        qml.write_text("Item {}\n")
        self.fake("rpm", "printf 6.11.2")
        for words in ("try compiled-desktop", "nizho-part finish", "nizho-part is-out compiled-desktop"):
            self.assertEqual(self.run_step(step(words), **env), 0, self.said)
        listed = self.path("usr/share/nizho/left-out.tsv").read_text().split("\t")
        return qml.with_suffix(".qmlc").exists(), listed[0], listed[-1].strip()

    def test_compiled_or_left_out(self):
        self.tool("6.11.2")
        self.assertEqual(self.build(), (True, "", ""))
        self.assertEqual(self.build(NIZHO_BREAK="compiled-desktop")[:2], (False, "compiled-desktop"))
        self.tool("6.11.3")
        self.assertEqual(self.build(), (False, "compiled-desktop", "error: the tool is qmlcachegen 6.11.3, the image has qmlcachegen 6.11.2"))
        self.tool("6.11.2", makes=False)
        self.assertEqual(self.build()[:2], (False, "compiled-desktop"))
        self.tool("6.11.2").unlink()
        self.assertEqual(self.build()[:2], (False, "compiled-desktop"))


class FedoraChanges(Image):
    FILES = {
        "etc/tuned/ppd.conf": "[main]\ndefault=balanced\n\n[battery]\nbalanced=balanced-battery\n",
        "etc/xdg/autostart/org.kde.kalendarac.desktop": "[Desktop Entry]\nExec=kalendarac\n",
        "etc/sysconfig/wpa_supplicant": '# x\nOTHER_ARGS="-s"\n',
        "etc/xdg/autostart/sealertauto.desktop": "[Desktop Entry]\nName=SELinux Troubleshooter\nExec=/usr/bin/seapplet\nType=Application\n",
    }

    def test_each_change_fits_or_leaves_fedoras_file_as_it_was(self):
        for part, name in (("battery-profiles", "etc/tuned/ppd.conf"), ("calendar-memory", "etc/xdg/autostart/org.kde.kalendarac.desktop"),
                           ("hotspot-refuse", "etc/sysconfig/wpa_supplicant"), ("selinux-popup", "etc/xdg/autostart/sealertauto.desktop")):
            for way in ("fits", "changed", "switch", "gone"):
                with self.subTest(part=part, way=way):
                    shutil.rmtree(self.root)
                    file = self.path(name)
                    file.parent.mkdir(parents=True)
                    text = self.FILES[name]
                    file.write_text(text)
                    for base in ("balanced-battery", "powersave"):
                        (self.root / f"usr/lib/tuned/profiles/{base}").mkdir(parents=True)
                        (self.root / f"usr/lib/tuned/profiles/{base}/tuned.conf").write_text("[main]\n")
                    unit = self.path("usr/lib/systemd/system/wpa_supplicant.service")
                    unit.parent.mkdir(parents=True)
                    unit.write_text("[Service]\nEnvironmentFile=-/etc/sysconfig/wpa_supplicant\nExecStart=wpa_supplicant $OTHER_ARGS\n")
                    if way == "changed":
                        text = "".join(" " + l for l in text.splitlines(keepends=True))
                        file.write_text(text)
                    if way == "gone":
                        file.unlink()
                    env = {"NIZHO_BREAK": part} if way == "switch" else {}
                    self.assertEqual(self.run_step(step(f"try {part} "), **env), 0, self.said)
                    self.assertEqual(list(self.out()), [] if way == "fits" else [part], self.said)
                    if way == "fits":
                        self.assertNotEqual(file.read_text(), text)
                    elif way == "gone":
                        self.assertFalse(file.exists())
                    else:
                        self.assertEqual(file.read_text(), text)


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
        for part, stage in (("dock", "dock-builder"), ("ribbon-dock", "ribbon-builder"), ("wheel", "wheel-builder"), ("edit-window", "wheel-builder"),
                            ("paste-program", "wheel-builder"), ("lockscreen", "wheel-builder"), ("crest", "wheel-builder"), ("first-picture", "wheel-builder"), ("swipes", "gestures-builder"), ("crest-edge", "gestures-builder")):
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
    PROGRAMS = {"wheel": ["usr/bin/nizho-wheel"], "edit-window": ["usr/bin/nizho-edit"], "crest": ["usr/bin/nizho-crest"],
                "ribbon-dock": ["usr/bin/nizho-ribbon-dock"], "paste-program": ["usr/libexec/nizho-paste", "usr/libexec/nizho-copied"],
                "first-picture": ["usr/libexec/nizho-first-picture"],
                "swipes": [KWIN + "/nizho-gestures.so"], "crest-edge": [KWIN + "/nizho-crest-edge.so"]}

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
        for name in re.findall(r"^COPY --from=\S+ \S+ +/(usr/(?:bin|libexec)/\S+)$", TEXT, re.M) + sum(cls.PROGRAMS.values(), []):
            (cls.whole / name).parent.mkdir(parents=True, exist_ok=True)
            (cls.whole / name).touch()
        for name in re.findall(r"nizho-settings-gtk /(usr/bin/\S+)", TEXT):
            if not (cls.whole / name).exists():
                (cls.whole / name).symlink_to("nizho-settings-gtk")
        wants = cls.whole / "etc/systemd/user/graphical-session.target.wants"
        wants.mkdir(parents=True)
        for unit in (cls.whole / "usr/lib/systemd/user").glob("nizho-*.service"):
            (wants / unit.name).symlink_to(f"/usr/lib/systemd/user/{unit.name}")
        (cls.whole / "usr/share/nizho/plasma-desktop/org.kde.desktopcontainment").mkdir(parents=True)
        for name in ("com.github.zzag.dynamic",):
            (cls.whole / "usr/share/plasma/wallpapers" / name).mkdir(parents=True)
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
            for name in self.PROGRAMS.get(part, []):
                (self.root / name).unlink()     # as its builder stage leaves it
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
                listed = self.leave_out(part).splitlines()
                self.assertEqual(listed[0], "\t".join([part, *PARTS[part], "error: it does not fit"]))
                self.assertEqual([l.split("\t")[0] for l in listed[1:]], ["typing"] if part == "typing-password" else [])
                lost = self.pointing_to_nothing()
                if part == "ribbon-dock":       # this one brings Classic in, see leave-out.sh
                    self.assertEqual(lost, ["usr/lib/systemd/user/nizho-ribbon-dock.service: /usr/bin/nizho-ribbon-dock"])
                    unit = (self.root / "usr/lib/systemd/user/nizho-ribbon-dock.service").read_text()
                    self.assertIn("OnFailure=nizho-dock-fallback.service", unit)
                else:
                    self.assertEqual(lost, [])
                self.assertTrue((self.root / "usr/share/nizho/left-out.tsv").stat().st_mode & 0o004)

    def test_all_parts_at_once(self):
        self.assertEqual([l.split("\t")[0] for l in self.leave_out(*PARTS).splitlines()], list(PARTS))
        self.assertEqual(len(self.pointing_to_nothing()), 1)

    def typing_program(self):
        return [n for names in self.FCITX.values() for n in names if (self.root / n).exists()]

    def test_the_administrators_password_never_goes_through_the_typing_program(self):
        """KWin starts fcitx5 for an account that chose typing earlier: with the window's exception gone, it must be gone."""
        listed = self.leave_out("typing-password")
        self.assertEqual(self.typing_program(), [])
        self.assertFalse((self.root / "usr/bin/nizho-typing").exists())
        self.assertIn("\n" + "\t".join(["typing", *PARTS["typing"], "typing-password is left out"]), listed)
        self.leave_out("typing")
        self.assertEqual(self.typing_program(), [])
        listed = self.leave_out("typing", "typing-password")
        self.assertIn("\t".join(["typing", *PARTS["typing"], "error: it does not fit"]), listed, "its own reason stays")
        self.leave_out("wheel")
        self.assertEqual(len(self.typing_program()), sum(map(len, self.FCITX.values())))
        self.assertTrue((self.root / "usr/libexec/nizho-polkit-agent-env").exists())

    def test_a_typing_program_that_cannot_go_stops_the_build(self):
        self.image()
        self.assertEqual(self.run_step("sh /tmp/part/nizho-part out typing-password x"), 0, self.said)
        self.assertNotEqual(self.run_step(step("nizho-part finish"), REFUSE="1"), 0)
        self.assertIn("could not take typing away", self.said)
        # A package with another name brings it.
        self.image()
        (self.root / "packages/fcitx5-data").unlink()
        self.assertEqual(self.run_step("sh /tmp/part/nizho-part out typing-password x"), 0, self.said)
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

    def test_a_widget_on_the_desktop_keeps_its_place_and_settings(self):
        self.leave_out("desktop-widgets", "dot-widgets", "top-bar-menu")
        applets = self.root / "usr/share/plasma/plasmoids"
        names = [p.name for p in applets.iterdir() if re.match(r"org\.nizho\.(widget\.|dot|quicksettings)", p.name)]
        self.assertGreater(len(names), 20)
        for name in names:
            with self.subTest(name=name):
                package, ours = applets / name, self.whole / "usr/share/plasma/plasmoids" / name
                about = json.loads((package / "metadata.json").read_text())
                self.assertIs(about.pop("NoDisplay"), True, "not offered in the list of widgets")
                self.assertEqual(about, json.loads((ours / "metadata.json").read_text()))
                self.assertTrue((package / "contents/left-out").exists())
                self.assertEqual([p.name for p in (package / "contents/ui").iterdir()], ["main.qml"])
                self.assertNotRegex((package / "contents/ui/main.qml").read_text(), r"import org\.nizho|plasma\.private")
                if (ours / "contents/config").exists():
                    self.assertEqual(snapshot(package / "contents/config"), snapshot(ours / "contents/config"))
        # The dots for the camera and the microphone, and the pill, are other parts.
        for name in ("org.nizho.statuspill", "org.nizho.launcher"):
            self.assertEqual(snapshot(applets / name), snapshot(self.whole / "usr/share/plasma/plasmoids" / name))
        # And what they import of ours is still there: without it the pill and its dots do not load.
        ours = {m for name in ("org.nizho.statuspill", "org.nizho.launcher") for f in (applets / name).rglob("*.qml")
                for m in re.findall(r"^import (org\.nizho\.\w+)", f.read_text(), re.M)}
        self.assertIn("org.nizho.dot", ours)
        for m in sorted(ours):
            self.assertTrue((self.root / "usr/lib64/qt6/qml" / Path(*m.split(".")) / "qmldir").is_file(), m)

    def test_without_crest_the_dots_still_hear_about_full_screen_windows(self):
        self.leave_out("crest")
        self.assertTrue((self.root / "usr/share/kwin/scripts/nizho-crest-cover/metadata.json").exists())
        self.assertFalse((self.root / KWIN / "nizho-crest-edge.so").exists())


class Lists(unittest.TestCase):
    def test_every_part_is_used_named_and_has_its_steps(self):
        used = set(re.findall(r"nizho-part (?:try|make|out) ([a-z-]+)", TEXT)) | {"swipes", "crest-edge"}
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
        self.assertIn("make-qml-cache.sh", FINAL[at:], "a stand-in of a widget is compiled too, not what it replaced")

    def test_what_must_stop_the_build_does_not_go_through_it(self):
        for words in ("flathub.sha256", "disable-publishing=yes", "DefaultZone=nizho", "dhcp-send-hostname=0", "dhcp-duid=ll",
                      "01_repository_dns_check.sh", "rpm-ostree-countme.timer", "unbound-anchor.timer", "flatpak-add-fedora-repos.service", "raop-discover",
                      "/etc/brlapi.key", "nizho-link-types", "kdeconnect.daemon.desktop", 'c.setdefault("transports"'):
            for run in steps(TEXT, words):
                self.assertNotIn("nizho-part", run, words)
        self.assertNotIn("NIZHO_BREAK=", TEXT.replace("ARG NIZHO_BREAK=\n", "").replace("NIZHO_BREAK spoils", ""), "nothing is spoiled unless asked for")


if __name__ == "__main__":
    unittest.main()
