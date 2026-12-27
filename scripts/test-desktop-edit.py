#!/usr/bin/python3 -I
"""Tests of "Edit widgets" (desktop/plasma-desktop-edit): how it is put in the image, that a Plasma it does not fit
leaves Plasma's own desktop, the look at each sign-in, and that the panel offers what the widgets can do."""
import hashlib
import importlib.machinery
import importlib.util
import io
import json
import os
import re
import shutil
import stat
import subprocess
import tempfile
import unittest
from contextlib import redirect_stdout
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
OURS = ROOT / "desktop/plasma-desktop-edit"
PLASMA = Path("/usr/share/plasma/plasmoids/org.kde.desktopcontainment")
TARGET = "/usr/share/nizho/plasma-desktop/org.kde.desktopcontainment"
LINK = ".local/share/plasma/plasmoids/org.kde.desktopcontainment"

loader = importlib.machinery.SourceFileLoader("install_desktop_edit", str(OURS / "install-desktop-edit"))
spec = importlib.util.spec_from_loader("install_desktop_edit", loader)
install = importlib.util.module_from_spec(spec)
install.__dict__["__file__"] = str(OURS / "install-desktop-edit")
import sys
sys.dont_write_bytecode = True
loader.exec_module(install)


def old_lines():
    """The lines the patch expects, one block per hunk: enough of Plasma's main.qml for it to fit."""
    hunks = re.split(r"(?m)^@@.*\n", (OURS / "main.qml.patch").read_text())[1:]
    return "// other lines\n".join("".join(l[1:] for l in h.splitlines(keepends=True) if l[0] in " -") for h in hunks)


class InstallTest(unittest.TestCase):
    def setUp(self):
        self.dir = Path(self.enterContext(tempfile.TemporaryDirectory()))
        self.plasma = self.dir / "plasma"
        (self.plasma / "contents/ui").mkdir(parents=True)
        (self.plasma / "metadata.json").write_text("{}")
        (self.plasma / "contents/config").mkdir()
        self.settings = self.plasma / "contents/config/main.xml"
        self.settings.write_text('<kcfg>\n  <group name="General">\n    <entry name="icon" type="String"/>\n  </group>\n</kcfg>\n')
        (self.plasma / "contents/ui/FolderView.qml").write_text("// as it came\n")

    def run_install(self, main, ours=OURS):
        (self.plasma / "contents/ui/main.qml").write_text(main)
        target = self.dir / "nizho/plasma-desktop/desktop"
        out = io.StringIO()
        with redirect_stdout(out):
            install.main(self.plasma, ours, target)
        self.assertEqual((self.plasma / "contents/ui/main.qml").read_text(), main, "Plasma's own file is left alone")
        return target, out.getvalue()

    def test_plasmas_package_with_our_files(self):
        target, said = self.run_install(old_lines())
        text = (target / "contents/ui/main.qml").read_text()
        self.assertIn('source: "nizho/EditWidgets.qml"', text)
        self.assertEqual((target / "contents/ui/FolderView.qml").read_text(), "// as it came\n")
        self.assertEqual({p.name for p in (target / "contents/ui/nizho").iterdir()},
                         {p.name for p in OURS.iterdir() if p.suffix in (".qml", ".js")})
        self.assertIn("::warning::Edit widgets has not been tried", said, "a main.qml nobody has looked at is named")

    def test_a_plasma_it_does_not_fit_gets_nothing(self):
        target, _ = self.run_install(old_lines())
        self.assertTrue(target.exists())
        for changed in (old_lines().replace("configKey", "otherKey").replace("cellWidth:", "cell:"), old_lines() * 2, ""):
            target, said = self.run_install(changed)
            self.assertFalse(target.exists(), "an older copy goes too")
            self.assertIn("::warning::Edit widgets is left out", said)

    def test_the_places_have_a_setting(self):
        was = self.settings.read_text()
        target, _ = self.run_install(old_lines())
        entries = re.findall(r'<entry name="(\w+)"', (target / "contents/config/main.xml").read_text())
        self.assertEqual(entries, ["nizhoPlaces", "icon"])
        self.assertIn("Plasmoid.configuration.nizhoPlaces", (target / "contents/ui/nizho/EditWidgets.qml").read_text())
        self.assertEqual(self.settings.read_text(), was, "Plasma's own file is left alone")
        # Without a place for it, edit mode would forget: Plasma's desktop is used as it is.
        self.settings.write_text("<kcfg/>")
        target, said = self.run_install(old_lines())
        self.assertFalse(target.exists())
        self.assertIn("::warning::Edit widgets is left out", said)

    def test_the_versions_looked_at(self):
        rows = [l.split() for l in (OURS / "UPSTREAM").read_text().splitlines() if l and not l.startswith("#")]
        self.assertTrue(rows)
        for version, checksum, state in rows:
            self.assertRegex(version, r"^\d+\.\d+\.\d+$")
            self.assertRegex(checksum, r"^[0-9a-f]{64}$")
            self.assertIn(state, ("tried", "read"))

    def test_a_plasma_that_was_only_read_is_named(self):
        main = old_lines()
        checksum = hashlib.sha256(main.encode()).hexdigest()
        ours = self.dir / "ours"
        shutil.copytree(OURS, ours)
        for state, words in (("read", "::warning::Edit widgets has only been compared with Plasma 9.9.9"), ("tried", "")):
            (ours / "UPSTREAM").write_text("9.9.9 %s %s\n" % (checksum, state))
            target, said = self.run_install(main, ours)
            self.assertTrue(target.exists())
            self.assertEqual("::warning::" in said, state == "read", said)
            self.assertIn(words, said)

    @unittest.skipUnless((PLASMA / "contents/ui/main.qml").exists(), "no Plasma desktop here")
    def test_the_plasma_of_this_computer(self):
        target, said = self.run_install((PLASMA / "contents/ui/main.qml").read_text())
        self.assertTrue(target.exists(), said)

    def test_the_image_links_new_accounts_to_it(self):
        text = (ROOT / "Containerfile").read_text()
        self.assertIn("ln -s %s /etc/skel/%s" % (TARGET, LINK), text)
        self.assertLess(text.index("COPY desktop/plasma-widget-privacy "), text.index("install-desktop-edit"))
        self.assertIn("systemctl --global enable nizho-desktop-guard.service", text)


class GuardTest(unittest.TestCase):
    def setUp(self):
        self.dir = Path(self.enterContext(tempfile.TemporaryDirectory()))
        self.home, self.run_dir, self.bin = (self.dir / n for n in ("home", "run", "bin"))
        for d in (self.home, self.run_dir, self.bin):
            d.mkdir()
        self.desktop = self.dir / "usr/share/nizho/plasma-desktop/org.kde.desktopcontainment"
        self.desktop.mkdir(parents=True)
        (self.desktop / "metadata.json").write_text("{}")
        self.link = self.home / LINK
        self.link.parent.mkdir(parents=True)
        self.note = self.home / ".local/state/nizho/desktop-did-not-load"
        self.fake("busctl", 'echo \'s "1 of 1"\'')
        self.fake("systemctl", 'echo "$@" >> "%s/calls"' % self.dir)

    def fake(self, name, body):
        path = self.bin / name
        path.write_text("#!/bin/bash\n" + body + "\n")
        path.chmod(path.stat().st_mode | stat.S_IXUSR)

    def guard(self, *args):
        env = {"HOME": str(self.home), "XDG_RUNTIME_DIR": str(self.run_dir), "PATH": "%s:/usr/bin" % self.bin, "NIZHO_GUARD_WAIT": "1", "NIZHO_GUARD_ASK": "1"}
        subprocess.run(["bash", str(OURS / "nizho-desktop-guard"), *args], env=env, check=True, timeout=30, stderr=subprocess.DEVNULL)
        calls = self.dir / "calls"
        return calls.read_text().split("\n")[:-1] if calls.exists() else []

    def test_a_desktop_that_loaded_stays(self):
        self.link.symlink_to(self.desktop)
        (self.run_dir / "nizho-desktop-loaded").touch()
        self.assertEqual(self.guard(), [])
        self.assertTrue(self.link.is_symlink())
        self.assertFalse((self.run_dir / "nizho-desktop-loaded").exists(), "the next sign-in starts without it")

    def test_a_desktop_that_did_not_load_makes_way_for_plasmas(self):
        self.link.symlink_to(self.desktop)
        self.assertEqual(self.guard(), ["--user restart plasma-plasmashell.service"])
        self.assertFalse(self.link.is_symlink())
        self.assertTrue((self.desktop / "metadata.json").exists(), "only the account's link goes")
        self.assertEqual(len(self.guard()), 1, "once")

    def test_it_is_tried_once_more_at_the_next_sign_in(self):
        # A computer that was only slow keeps "Edit widgets".
        self.link.symlink_to(self.desktop)
        self.guard()
        self.guard("again")
        self.assertEqual(self.link.readlink(), self.desktop)
        (self.run_dir / "nizho-desktop-loaded").touch()
        self.assertEqual(len(self.guard()), 1)
        self.assertTrue(self.link.is_symlink())
        self.assertFalse(self.note.exists(), "the next time counts as the first again")
        # One that fails twice in a row stays with Plasma's desktop.
        self.guard()
        self.guard("again")
        self.assertEqual(len(self.guard()), 3)
        self.guard("again")
        self.assertFalse(self.link.is_symlink())
        self.assertFalse(self.note.exists())

    def test_the_second_try_never_replaces_what_the_person_put_there(self):
        self.link.symlink_to(self.desktop)
        self.guard()
        self.link.mkdir()
        self.guard("again")
        self.assertFalse(self.link.is_symlink())
        self.link.rmdir()
        # Nor does it bring back one that has left the image.
        (self.desktop / "metadata.json").unlink()
        self.guard("again")
        self.assertFalse(self.link.is_symlink())

    def test_a_shell_that_never_answers_changes_nothing(self):
        self.link.symlink_to(self.desktop)
        self.fake("busctl", "exit 1")
        self.assertEqual(self.guard(), [])
        self.assertTrue(self.link.is_symlink())

    def test_another_kind_of_desktop_changes_nothing(self):
        # Someone's own desktop package from elsewhere does not load ours.
        self.link.symlink_to(self.desktop)
        self.fake("busctl", 'echo \'s "0 of 1"\'')
        self.assertEqual(self.guard(), [])
        self.assertTrue(self.link.is_symlink())

    def test_it_knows_every_name_of_the_desktop_that_loads_ours(self):
        # A desktop with files is a "folder" to Plasma's shell, and takes its files from desktopcontainment.
        names = ["org.kde.desktopcontainment", "org.kde.plasma.folder"]
        for meta in PLASMA.parent.glob("*/metadata.json"):
            data = json.loads(meta.read_text())
            if data.get("X-Plasma-RootPath") == "org.kde.desktopcontainment":
                self.assertIn(data["KPlugin"]["Id"], names, "a name to add to the guard")
        for name in names:
            self.link.unlink(missing_ok=True)
            self.link.symlink_to(self.desktop)
            self.fake("busctl", 'case "$*" in *\'"%s"\'*) echo \'s "1 of 1"\' ;; *) echo \'s "0 of 1"\' ;; esac' % name)
            self.guard()
            self.assertFalse(self.link.is_symlink(), name)

    def test_the_second_try_comes_before_plasmas_shell(self):
        unit = (OURS / "nizho-desktop-again.service").read_text()
        self.assertIn("Before=plasma-plasmashell.service\n", unit)
        self.assertIn("ConditionPathExists=%S/nizho/desktop-did-not-load\n", unit)
        self.assertIn("ExecStart=/usr/libexec/nizho-desktop-guard again\n", unit)
        text = (ROOT / "Containerfile").read_text()
        self.assertIn("nizho-desktop-again.service /usr/lib/systemd/user/", text)
        self.assertRegex(text, r"systemctl --global enable .*nizho-desktop-again\.service")

    def test_anything_else_is_left_alone(self):
        self.assertEqual(self.guard(), [])
        # A link that leads nowhere: Plasma already uses its own desktop.
        self.link.symlink_to(self.dir / "gone/nizho/plasma-desktop/org.kde.desktopcontainment")
        self.assertEqual(self.guard(), [])
        self.assertTrue(self.link.is_symlink())
        # A desktop package the person put there.
        self.link.unlink()
        other = self.dir / "other"
        other.mkdir()
        (other / "metadata.json").write_text("{}")
        self.link.symlink_to(other)
        self.assertEqual(self.guard(), [])
        self.assertTrue(self.link.is_symlink())


class PanelTest(unittest.TestCase):
    CATALOG = (OURS / "Catalog.js").read_text()

    def test_it_offers_every_widget_in_the_sizes_its_settings_have(self):
        rows = re.findall(r'plugin: "([\w.]+)", name: msg\("([^"]+)"\), view: "(\w+)", sizes: \[([^\]]*)\]', self.CATALOG)
        offered = {plugin: "".join(re.findall(r'"([SML])"', sizes)) for plugin, _, _, sizes in rows}
        have = {}
        for folder in sorted((ROOT / "desktop").glob("plasma-widget-*")):
            plugin = json.loads((folder / "metadata.json").read_text())["KPlugin"]["Id"]
            page = (folder / "contents/ui/configGeneral.qml").read_text()
            have[plugin] = "".join(re.findall(r'value: "([SML])"', page))
        self.assertEqual(offered, have)
        for _, _, view, _ in rows:
            self.assertTrue((ROOT / "desktop/plasma-ribbon-common" / (view + ".qml")).exists())

    def test_plain_words(self):
        for path in sorted(OURS.iterdir()):
            text = path.read_text()
            self.assertNotIn("\u2014", text, path.name)
            if path.suffix in (".qml", ".js"):
                for word in re.findall(r'"([^"\n]*)"', text):
                    self.assertNotRegex(word, r"(?i)\b(secure|protected|safe|100 ?%)\b", path.name)


if __name__ == "__main__":
    unittest.main()
