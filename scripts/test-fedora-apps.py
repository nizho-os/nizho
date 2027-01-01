#!/usr/bin/env python3
"""Test scripts/make-fedora-apps.py on small made-up lists, offline.

    python3 -I scripts/test-fedora-apps.py
"""
import contextlib
import gzip
import importlib.util
import io
import json
import re
import struct
import sys
import tempfile
import unittest
import zlib
from importlib.machinery import SourceFileLoader
from pathlib import Path
from unittest import mock

ROOT = Path(__file__).resolve().parent.parent
sys.dont_write_bytecode = True


def load(name, path):
    loader = SourceFileLoader(name, str(path))
    module = importlib.util.module_from_spec(importlib.util.spec_from_loader(name, loader))
    loader.exec_module(module)
    return module


apps_tool = load("make_fedora_apps", ROOT / "scripts" / "make-fedora-apps.py")


def png(side=128, broken=False):
    def chunk(tag, body):
        return struct.pack(">I", len(body)) + tag + body + struct.pack(">I", zlib.crc32(tag + body))
    data = (b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", struct.pack(">IIBBBBB", side, side, 8, 0, 0, 0, 0))
            + chunk(b"IDAT", zlib.compress(b"\0" * (side + 1) * side)) + chunk(b"IEND", b""))
    return data[:-20] if broken else data


def app(ident, name, package, more="", category="Utility", icon=None):
    icon = f'<icon type="cached" width="128" height="128">{icon}</icon>' if icon else ""
    return (f'<component type="desktop"><id>{ident}</id><pkgname>{package}</pkgname><name>{name}</name>'
            f'<name xml:lang="de">Anders</name><summary>One line</summary>{icon}'
            f'<categories><category>{category}</category></categories><project_license>MIT</project_license>{more}</component>')


def answer(package, *files, source=None, requires=()):
    menu = [] if any("/applications/" in f for f in files) else [f"/usr/share/applications/{package}.desktop"]
    return "\n".join([f"P {package} {source or package}-1-1.fc44.src.rpm", *menu, *files, "==requires", *requires, ""])


KITTY = app("kitty", "kitty", "kitty", category="TerminalEmulator", icon="kitty.png")
XTERM = app("xterm.desktop", "XTerm", "xterm", category="TerminalEmulator")
GPARTED = app("gparted.desktop", "GParted", "gparted", icon="gparted.png")
CHESS = app("org.dreamchess.dreamchess", "DreamChess", "dreamchess")
FILES = {
    "kitty": answer("kitty", "/usr/bin/kitty"), "xterm": answer("xterm"), "dreamchess": answer("dreamchess", "/usr/bin/dreamchess"),
    "gparted": answer("gparted", "/usr/share/polkit-1/actions/org.gnome.gparted.policy"),
}


class Lists(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.dir = Path(folder.name)
        self.data = self.dir / "data"
        for size in ("128x128", "64x64"):
            (self.data / "icons/fedora" / size).mkdir(parents=True)
        (self.data / "xml").mkdir()
        self.icon("kitty.png", png())
        self.icon("gparted.png", png())
        self.log = ""
        self.runs = 0
        for limit in ("MIN_FEDORA", "MIN_FLATHUB", "MIN_LEFT", "MIN_INSTALLED", "MIN_IMAGE_PACKAGES"):
            patch = mock.patch.object(apps_tool, limit, 1)
            patch.start()
            self.addCleanup(patch.stop)
        patch = mock.patch.object(apps_tool, "MAX_NO_ICON", 1)
        patch.start()
        self.addCleanup(patch.stop)

    def icon(self, name, data, size="128x128"):
        (self.data / "icons/fedora" / size / name).write_bytes(data)

    def call(self, *argv, stdin=""):
        out, err = io.StringIO(), io.StringIO()
        with contextlib.redirect_stdout(out), contextlib.redirect_stderr(err), mock.patch("sys.stdin", io.StringIO(stdin)):
            code = apps_tool.main([str(a) for a in argv])
        self.log = err.getvalue()
        return code, out.getvalue()

    def make(self, *fedora, flathub=(), files=None, raw=None, expect=0):
        """Run "make" and return {id: app}, or the log when it is expected to fail."""
        self.runs += 1
        head = '<?xml version="1.0"?><components version="0.8">'
        (self.data / "xml/fedora.xml.gz").write_bytes(raw or gzip.compress(f"{head}{''.join(fedora)}</components>".encode()))
        theirs = self.dir / "flathub.xml.gz"
        theirs.write_bytes(gzip.compress(f"{head}{''.join(flathub) or app('org.x.Y', 'Y', 'y')}</components>".encode()))
        (self.dir / "files").write_text("".join(files if files is not None else FILES.values()))
        self.out = self.dir / f"out{self.runs}"
        code, _ = self.call("make", self.data, theirs, self.dir / "files", "44", self.out)
        self.assertEqual(code, expect, self.log)
        if expect:
            return self.log
        self.text = (self.out / "apps.json").read_text()
        return {a["id"]: a for a in json.loads(self.text)["apps"]}

    # -- which kind
    def test_kitty_is_a_terminal_and_gparted_needs_the_computer(self):
        got = self.make(KITTY, XTERM, GPARTED, CHESS)
        self.assertEqual({k: (a["kind"], a["install"]) for k, a in got.items()}, {
            "kitty": ("terminal", True), "xterm": ("terminal", False), "gparted": ("computer", False),
            "org.dreamchess.dreamchess": ("container", True)})

    def test_what_a_package_needs_counts_too(self):
        plain = "/usr/bin/x"
        files = [
            answer("blivet-gui", plain, requires=["blivet-gui-runtime = 2.6"], source="blivet-gui"),
            answer("blivet-gui-runtime", "/usr/share/polkit-1/actions/x.policy", source="blivet-gui"),
            answer("partitions", plain, requires=["libkpmcore.so.14()(64bit)"]),
            answer("malcontent-control", plain, requires=["malcontent(x86-64) = 0.14"], source="malcontent"),
            answer("malcontent", "/usr/lib/systemd/system/x.service", source="malcontent"),
            answer("reader", plain, requires=["cups", "libc.so.6()(64bit)", "/usr/bin/sh"]),
            answer("cups", "/usr/lib/systemd/system/cups.service"),
        ]
        names = ("blivet-gui", "partitions", "malcontent-control", "reader")
        got = self.make(*(app(n, n, n) for n in names), files=files)
        self.assertEqual([got[n]["kind"] for n in names], ["computer", "computer", "computer", "container"])

    def test_the_terminals_are_the_ones_nizho_dev_starts(self):
        self.assertEqual(apps_tool.TERMINALS, set(load("nizho_dev", ROOT / "system" / "nizho-dev").TERMINALS))

    # -- which apps
    def test_nothing_that_is_on_flathub(self):
        other_id = app("old.id", "Old", "gparted", "<provides><id>org.gparted.GParted.desktop</id></provides>")
        got = self.make(
            KITTY, other_id, CHESS, app("menu.id", "By menu", "xterm", '<launchable type="desktop-id">org.menu.App.desktop</launchable>'),
            app("com.Same.ID", "Something", "kitty"), app("org.renamed.New", "New", "kitty"),
            flathub=[app("com.same.id", "Else", "x"), app("org.gparted.GParted", "G", "x"), app("a.b.c", " dreamCHESS ", "x"),
                     app("org.menu.App", "M", "x"), app("q.w.e", "Q", "x", "<provides><id>org.renamed.New</id></provides>")])
        self.assertEqual(set(got), {"kitty"})

    def test_a_shared_other_id_is_not_the_same_app(self):
        shared = "<provides><id>com.system76.CosmicApplication</id></provides>"
        got = self.make(app("com.cosmic.Files", "COSMIC Files", "kitty", shared), flathub=[app("com.cosmic.Calc", "Calc", "x", shared)])
        self.assertEqual(set(got), {"com.cosmic.Files"})

    def test_nothing_that_is_in_the_image(self):
        self.make(KITTY, XTERM, GPARTED, CHESS)
        menu = self.dir / "menu"
        menu.mkdir()
        (menu / "gparted.desktop").write_text("")
        code, _ = self.call("install", self.out, self.dir / "dest", menu, stdin="xterm\nbash\n")
        self.assertEqual(code, 0, self.log)
        left = json.loads((self.dir / "dest/apps.json").read_text())["apps"]
        self.assertEqual([a["id"] for a in left], ["org.dreamchess.dreamchess", "kitty"])
        self.assertEqual([p.name for p in (self.dir / "dest/icons").iterdir()], ["kitty.png"])

    def test_no_package_no_menu_entry_no_app(self):
        got = self.make(KITTY, CHESS, GPARTED, files=[FILES["kitty"], answer("gparted", "/usr/share/applications/a.desktop",
                                                                              "/usr/share/applications/b.desktop")])
        self.assertEqual(set(got), {"kitty"})
        self.assertIn("1 are no longer in Fedora, 1 have no menu entry", self.log)

    def test_two_apps_in_one_package(self):
        menus = ("/usr/share/applications/one.desktop", "/usr/share/applications/two.desktop")
        got = self.make(app("one.desktop", "One", "pair"), app("two.desktop", "Two", "pair"), app("again", "One", "pair", '<launchable type="desktop-id">one.desktop</launchable>'),
                        files=[answer("pair", *menus)])
        self.assertEqual({k: (a["package"], a["menu"]) for k, a in got.items()}, {"one": ("pair", "one"), "two": ("pair", "two")})

    # -- other people's text
    def test_markup_quotes_and_control_characters(self):
        nasty = ("<description><p>&lt;a href=\"https://x\"&gt;Click&lt;/a&gt; &amp;amp; <em>so</em> &#x202E;abc \"it's\"\u200b</p>"
                 "<p xml:lang='de'>Nein</p><ul><li>$(reboot) `id`</li></ul></description>")
        got = self.make(app("n", "&lt;b&gt;A \"B\"&lt;/b&gt;\n  &amp; 'C'", "kitty", nasty))["n"]
        self.assertEqual(got["name"], "<b>A \"B\"</b> & 'C'")
        self.assertEqual(got["description"], [["p", "<a href=\"https://x\">Click</a> &amp; so abc \"it's\""], ["li", "$(reboot) `id`"]])

    def test_marks_that_nobody_sees(self):
        hidden = "\u061c\u2060\u2064\u206a\ufff9\U000e0041\u202e\u2067"
        got = self.make(app("n", f"A{hidden}b", "kitty"), app("m", hidden, "kitty"), app("ar", "\u0645\u062d\u0631\u0631", "kitty"))
        self.assertEqual({k: a["name"] for k, a in got.items()}, {"n": "Ab", "ar": "\u0645\u062d\u0631\u0631"})

    def test_a_list_written_with_dashes(self):
        got = self.make(app("n", "N", "kitty", "<description><p>Hello.\n\n- One\n  more.\n\n- Two - three</p></description>"))["n"]
        self.assertEqual(got["description"], [["p", "Hello."], ["li", "One more."], ["li", "Two - three"]])

    def test_long_text_is_cut(self):
        got = self.make(app("n", "word " * 90, "kitty", f"<description>{'<p>' + 'word ' * 9000 + '</p>'}{'<p>x</p>' * 99}</description>"))["n"]
        self.assertLessEqual(len(got["name"]), 101)
        self.assertLessEqual(len(got["description"][0][1]), 1501)
        self.assertEqual(len(got["description"]), 40)

    def test_ids_and_packages_that_are_no_names(self):
        bad = [app("a/b", "Slash", "kitty"), app("../../etc/passwd", "Up", "kitty"), app("a b", "Space", "kitty"), app("", "None", "kitty"),
               app("opt", "Option", "--installroot=/"), app("shell", "Shell", "kitty;reboot"), app("noname", "", "kitty")]
        self.assertEqual(set(self.make(KITTY, *bad)), {"kitty"})
        self.assertEqual(self.log.count("left out"), 7)
        code, out = self.call("packages", self.data / "xml/fedora.xml.gz")
        self.assertEqual((code, out), (0, "kitty\n"))

    # -- pictures
    def test_pictures(self):
        self.icon("broken.png", png(broken=True))
        self.icon("broken.png", png(64), "64x64")
        self.icon("text.png", b"<svg/>")
        self.icon("huge.png", png(1024))
        self.icon("small.png", png(64), "64x64")
        (self.data / "icons/fedora/128x128/link.png").symlink_to("/etc/passwd")
        names = ("broken.png", "text.png", "huge.png", "small.png", "link.png", "../../../xml/fedora.xml.gz", "missing.png")
        got = self.make(*(app(f"a{i}", f"A{i}", "kitty", icon=n) for i, n in enumerate(names)), KITTY)
        self.assertEqual([got[f"a{i}"]["icon"] for i in range(7)], ["broken.png", None, None, "small.png", None, None, None])
        self.assertEqual((self.out / "icons/broken.png").read_bytes(), png(64))
        self.assertEqual({p.name for p in (self.out / "icons").iterdir()}, {"broken.png", "small.png", "kitty.png"})
        self.assertIn("a1: the picture 128x128/text.png is broken", self.log)

    # -- when the data is wrong
    def test_wrong_data_stops_with_a_clear_line(self):
        whole = gzip.compress(b"<components>" + KITTY.encode() + b"</components>")
        bomb = ('<!DOCTYPE c [<!ENTITY a "' + "x" * 1000 + '">'
                + "".join(f'<!ENTITY {n} "{f"&{m};" * 30}">' for m, n in zip("abcde", "bcdef")) + ']><components>&f;</components>')
        for raw, words in ((b"<components><component", "can't be read"), (whole[:-30], "can't be read"), (b"\x1f\x8bno", "can't be read"),
                           (gzip.compress(b"<components/>"), "has only 0 apps"), (bomb.encode(), "can't be read")):
            log = self.make(raw=raw, expect=1)
            self.assertRegex(log.splitlines()[-1], f"^make-fedora-apps: error: .*{words}")
            self.assertFalse((self.out / "apps.json").exists())

    def test_far_too_few_apps(self):
        for limit, words in (("MIN_FEDORA", "xml/fedora.xml.gz has only 2 apps"), ("MIN_FLATHUB", "flathub.xml.gz has only 1 apps"),
                             ("MIN_LEFT", "only 2 apps are left")):
            with mock.patch.object(apps_tool, limit, 3):
                self.assertIn(words, self.make(KITTY, GPARTED, expect=1))
        self.assertIn("only 0 apps are left", self.make(KITTY, files=[], expect=1))
        self.make(KITTY)
        with mock.patch.object(apps_tool, "MIN_IMAGE_PACKAGES", 1000):
            self.assertEqual(self.call("install", self.out, self.dir / "dest", self.dir, stdin="bash\n")[0], 1)
        self.assertIn("rpm named only 1 packages", self.log)

    def test_no_pictures_at_all_or_too_much(self):
        with mock.patch.object(apps_tool, "MAX_NO_ICON", 0.25):
            self.assertIn("too many apps have no picture", self.make(KITTY, XTERM, CHESS, expect=1))
        with mock.patch.object(apps_tool, "MAX_ICONS", 10):
            self.assertIn("too big", self.make(KITTY, expect=1))

    def test_the_same_input_gives_the_same_bytes(self):
        self.make(KITTY, XTERM, GPARTED, CHESS)
        first = self.text
        self.make(CHESS, GPARTED, XTERM, KITTY, files=reversed(FILES.values()))
        self.assertEqual(self.text, first)


class InTheImage(unittest.TestCase):
    def test_the_question_to_dnf_is_the_one_the_script_reads(self):
        self.assertIn(f'--qf "{apps_tool.QUERY}"', (ROOT / "Containerfile").read_text())

    def test_no_list_never_stops_the_image(self):
        text = (ROOT / "Containerfile").read_text()
        for run in re.findall(r"^RUN (?:.*\\\n)*.*$", text, re.M):
            if "make-fedora-apps.py" in run or "appstream-data" in run:
                self.assertRegex(run, "nizho-part (make|try) fedora-apps ")

    def test_the_list_is_made_after_the_last_package(self):
        text = (ROOT / "Containerfile").read_text()
        last = text[text.index("\nFROM quay.io/fedora/fedora-bootc"):]
        at = last.index("make-fedora-apps.py install")
        self.assertFalse(re.search(r"dnf (install|remove)|/usr/share/applications", last[at:].split("\n", 1)[1]))
        self.assertLess(at, last.index("mark-own-files.py &&"))


if __name__ == "__main__":
    unittest.main()
