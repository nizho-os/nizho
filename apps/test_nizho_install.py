import contextlib
import fcntl
import hashlib
import importlib.machinery
import importlib.util
import io
import json
import os
import re
import shlex
import signal
import stat
import struct
import subprocess
import sys
import tempfile
import time
import unittest
from contextlib import redirect_stderr, redirect_stdout
from types import SimpleNamespace
from unittest import mock

HERE = os.path.dirname(os.path.abspath(__file__))
loader = importlib.machinery.SourceFileLoader("nizho_install", os.path.join(HERE, "nizho-install"))
spec = importlib.util.spec_from_loader("nizho_install", loader)
nizho = importlib.util.module_from_spec(spec)
loader.exec_module(nizho)

FLATHUB_FILE = os.path.normpath(os.path.join(HERE, "..", "integrations", "archon", "flathub.flatpakrepo"))

SAMPLE = """[Context]
shared=network;ipc;
sockets=x11;pulseaudio;wayland;fallback-x11;
devices=dri;all;
filesystems=xdg-download:ro;xdg-documents;home;~/Projects:ro;!xdg-music;

[Session Bus Policy]
org.freedesktop.Notifications=talk
org.kde.StatusNotifierWatcher=talk
org.example.Hidden=none
"""


class Permissions(unittest.TestCase):
    def test_wide_and_narrow_are_split(self):
        wide, narrow = nizho.parse_permissions(SAMPLE)
        self.assertIn("Read and change your whole home folder", wide)
        self.assertTrue(any("every device" in s for s in wide))
        self.assertTrue(any("X11" in s for s in wide))
        self.assertIn("Connect to the internet", narrow)
        self.assertIn("Read your Downloads folder", narrow)
        self.assertIn("Read and change your Documents folder", narrow)
        self.assertIn("Read the folder ~/Projects", narrow)
        self.assertIn("Talk to 2 other services on the desktop bus: "
                      "org.freedesktop.Notifications, org.kde.StatusNotifierWatcher", narrow)

    def test_negated_permissions_are_not_listed(self):
        _, narrow = nizho.parse_permissions(SAMPLE)
        self.assertFalse(any("Music" in s for s in narrow))

    def test_no_permissions(self):
        self.assertEqual(nizho.parse_permissions(""), ([], []))
        self.assertIn("asks for no extra access", nizho.describe("X", "", ""))

    def test_system_files_are_only_read(self):
        # The app runs as the user, so Flatpak's read-write grant can't change them.
        wide, _ = nizho.parse_permissions("[Context]\nfilesystems=host-etc;host-os;\n")
        self.assertEqual(wide, ["Read the system's settings in /etc", "Read the system's files"])

    def test_progress_is_shown_in_a_terminal_only(self):
        with mock.patch.object(nizho.sys, "stdout") as out:
            out.isatty.return_value = True
            self.assertEqual(nizho.quiet(), [])
            out.isatty.return_value = False
            self.assertEqual(nizho.quiet(), ["--noninteractive"])

    NO_ACCESS = "asks for no extra access"

    def said(self, text):
        """The description of an app with this metadata, and its two lists."""
        return nizho.describe("X", "", text), *nizho.parse_permissions(text)

    def test_only_talking_to_one_service_is_not_no_access(self):
        text, wide, narrow = self.said("[Session Bus Policy]\norg.freedesktop.secrets=talk\n")
        self.assertNotIn(self.NO_ACCESS, text)
        self.assertEqual(narrow, ["Talk to 1 other service on the desktop bus: org.freedesktop.secrets"])

    def test_the_whole_system_bus_is_broad_access(self):
        text, wide, _ = self.said("[Context]\nsockets=system-bus;\n")
        self.assertNotIn(self.NO_ACCESS, text)
        self.assertEqual(wide, ["Talk to every service on the system bus, with no filter"])

    def test_the_whole_session_bus_is_broad_access(self):
        text, wide, _ = self.said("[Context]\nsockets=session-bus;\n")
        self.assertNotIn(self.NO_ACCESS, text)
        self.assertEqual(wide, ["Talk to every program and service on the desktop bus, with no filter"])

    def test_a_system_bus_name_is_listed(self):
        text, _, narrow = self.said("[System Bus Policy]\norg.freedesktop.UPower=talk\n")
        self.assertNotIn(self.NO_ACCESS, text)
        self.assertEqual(narrow, ["Talk to 1 other service on the system bus: org.freedesktop.UPower"])

    def test_talking_to_flatpak_itself_is_broad_access(self):
        text, wide, _ = self.said("[Session Bus Policy]\norg.freedesktop.Flatpak=talk\n")
        self.assertNotIn(self.NO_ACCESS, text)
        self.assertEqual(len(wide), 1)
        self.assertIn("outside its sandbox", wide[0])
        # The portal with a similar name is open to every app and is not the same thing.
        _, wide, narrow = self.said("[Session Bus Policy]\norg.freedesktop.portal.Flatpak=talk\n")
        self.assertEqual(wide, [])
        self.assertEqual(len(narrow), 1)

    def test_wildcard_names_are_broad_access(self):
        for policy, expect in (("*=talk", "Talk to every service on the desktop bus"),
                               ("org.kde.*=talk", "Talk to every service on the desktop bus whose name starts with org.kde."),
                               ("org.kde.*=own", "Take the name of every service on the desktop bus whose name starts with org.kde.")):
            text, wide, _ = self.said("[Session Bus Policy]\n" + policy + "\n")
            self.assertNotIn(self.NO_ACCESS, text, policy)
            self.assertEqual(wide, [expect])

    def test_owning_and_seeing_a_name_are_listed(self):
        text, _, narrow = self.said("[Session Bus Policy]\norg.example.A=own\norg.example.B=see\n")
        self.assertNotIn(self.NO_ACCESS, text)
        self.assertEqual(narrow, ["Take the name of 1 other service on the desktop bus: org.example.A",
                                  "See 1 other service on the desktop bus: org.example.B"])

    def test_a_hidden_name_alone_is_no_access(self):
        text, wide, narrow = self.said("[Session Bus Policy]\norg.example.Hidden=none\n")
        self.assertEqual((wide, narrow), ([], []))
        self.assertIn(self.NO_ACCESS, text)

    def test_the_session_folder_is_broad_access(self):
        text, wide, _ = self.said("[Context]\nfilesystems=xdg-run/pipewire-0:ro;\n")
        self.assertNotIn(self.NO_ACCESS, text)
        self.assertEqual(len(wide), 1)
        self.assertTrue(wide[0].startswith("Read pipewire-0 in your session folder"))

    def test_every_documented_permission_has_plain_words(self):
        # The names flatpak-metadata(5) lists for each key of [Context].
        documented = {
            "shared": "network ipc",
            "sockets": "x11 wayland fallback-x11 pulseaudio session-bus system-bus ssh-auth pcsc cups "
                       "gpg-agent inherit-wayland-socket",
            "devices": "dri input usb kvm all shm",
            "features": "devel multiarch bluetooth canbus per-app-dev-shm",
            "filesystems": "home home/a host host-os host-etc host-root xdg-desktop xdg-documents xdg-download "
                           "xdg-music xdg-pictures xdg-public-share xdg-videos xdg-templates xdg-documents/a "
                           "xdg-cache xdg-config xdg-data xdg-cache/a xdg-config/a xdg-data/a xdg-run/a /a ~/a ~ "
                           "home:ro home:rw ~/a:create",
        }
        for key, names in documented.items():
            for name in names.split():
                text, wide, narrow = self.said(f"[Context]\n{key}={name};\n")
                self.assertNotIn(self.NO_ACCESS, text, name)
                self.assertEqual(len(wide) + len(narrow), 1, name)
                self.assertNotIn("no plain words", text, name)

    def test_a_permission_without_plain_words_is_still_shown(self):
        for body in ("[Context]\nsockets=brand-new;\n", "[Context]\nfilesystems=xdg-run;\n",
                     "[Context]\nnew-key=1\n", "[Policy background]\nautostart=yes\n",
                     "[Session Bus Policy]\norg.example.A=everything\n"):
            text, wide, _ = self.said(body)
            self.assertNotIn(self.NO_ACCESS, text, body)
            self.assertEqual(len(wide), 1, body)
            self.assertIn("no plain words", wide[0], body)

    def test_other_permission_classes_are_listed(self):
        for body in ("[Context]\npersistent=.myapp;\n", "[USB Devices]\nenumerable-devices=all;\n"):
            text, wide, narrow = self.said(body)
            self.assertNotIn(self.NO_ACCESS, text, body)
            self.assertEqual(len(wide) + len(narrow), 1, body)

    def test_a_private_home_is_worded_as_one(self):
        _, _, narrow = self.said("[Context]\npersistent=.;\n")
        self.assertEqual(narrow, ["Keep its own private home folder, apart from yours"])

    def test_conditional_permissions_are_listed_and_a_never_true_one_is_not(self):
        _, wide, narrow = self.said("[Context]\nsockets=wayland;if:x11:!has-wayland;if:pcsc:false;\n")
        self.assertEqual(narrow, ["Show windows on your screen"])
        self.assertEqual(len(wide), 1)
        self.assertTrue(wide[0].endswith("(only in some sessions)"))

    def test_a_plain_grant_in_front_of_its_condition_is_not_a_full_one(self):
        _, wide, narrow = self.said("[Context]\ndevices=all;if:all:!has-input-device;\n")
        self.assertEqual(len(wide) + len(narrow), 1)
        self.assertTrue((wide + narrow)[0].endswith("(only in some sessions)"))
        _, wide, narrow = self.said("[Context]\ndevices=if:all:!has-input-device;all;\n")
        self.assertFalse((wide + narrow)[-1].endswith("(only in some sessions)"))

    def test_parts_that_grant_nothing_are_no_access(self):
        body = ("[Application]\nname=org.x.Y\nruntime=org.x.Platform/x86_64/1\n\n[Context]\nsockets=!x11;\n"
                "unset-environment=FOO;\n\n[Environment]\nA=b\n\n[Extension org.x.Y.Plugin]\ndirectory=p\n\n[X-DConf]\nmigrate-path=/a/\n")
        text, wide, narrow = self.said(body)
        self.assertEqual((wide, narrow), ([], []))
        self.assertIn(self.NO_ACCESS, text)

    def test_an_unreadable_permission_list_is_not_no_access(self):
        text, wide, _ = self.said("sockets=x11\n")
        self.assertNotIn(self.NO_ACCESS, text)
        self.assertEqual(len(wide), 1)
        self.assertIn("unknown", wide[0])

    def test_description_says_what_the_list_is_not(self):
        text = nizho.describe("VLC", "Plays video.", SAMPLE)
        self.assertIn("Broad access:", text)
        self.assertIn("don't make it safe", text)


class Catalog(unittest.TestCase):
    def test_catalog_file_is_valid_and_unique(self):
        import json
        with open(os.path.join(HERE, "apps.json")) as f:
            apps = json.load(f)
        ids = [a["id"] for a in apps]
        self.assertEqual(len(ids), len(set(ids)))
        for a in apps:
            self.assertTrue({"id", "name", "about", "category"} <= a.keys())
            self.assertIn(".", a["id"])

    def test_entries_follow_the_wording_rules(self):
        import json, re
        with open(os.path.join(HERE, "apps.json")) as f:
            apps = json.load(f)
        categories = {"Media", "Graphics", "Office", "Internet", "Utilities", "Developer"}
        banned = re.compile(r"full compatib|fully compatible|100%|drop-in|perfect|identical|exactly like|best |free of", re.I)
        names = [a["name"] for a in apps]
        self.assertEqual(len(names), len(set(names)))
        for a in apps:
            self.assertIn(a["category"], categories, a["id"])
            self.assertRegex(a["id"], r"^[A-Za-z0-9_]+(\.[A-Za-z0-9_-]+)+$", a["id"])
            self.assertTrue(a["about"].endswith("."), a["id"])
            self.assertLessEqual(len(a["about"]), 130, a["id"])
            self.assertIsNone(banned.search(a["about"]), a["id"])
            self.assertNotIn("\u2014", a["about"], a["id"])
            self.assertNotIn(" - ", a["about"], a["id"])

    def test_office_and_creative_stand_ins_are_listed(self):
        import json
        with open(os.path.join(HERE, "apps.json")) as f:
            listed = {a["id"] for a in json.load(f)}
        wanted = {
            "org.onlyoffice.desktopeditors", "org.libreoffice.LibreOffice", "org.gimp.GIMP",
            "org.kde.krita", "org.inkscape.Inkscape", "org.kde.kdenlive",
            "org.darktable.Darktable", "net.scribus.Scribus", "com.github.jeromerobert.pdfarranger",
        }
        self.assertEqual(wanted - listed, set())

    def test_stand_in_entries_never_claim_full_compatibility(self):
        import json
        with open(os.path.join(HERE, "apps.json")) as f:
            apps = {a["id"]: a for a in json.load(f)}
        for i in ("org.onlyoffice.desktopeditors", "org.libreoffice.LibreOffice"):
            self.assertIn("can differ", apps[i]["about"])
        for i in ("org.gimp.GIMP", "org.inkscape.Inkscape", "net.scribus.Scribus", "org.darktable.Darktable"):
            self.assertIn("in place of", apps[i]["about"])

    def test_every_capsule_app_is_on_the_list(self):
        # App Library installs through nizho, so an app on its grid must be on nizho's list too.
        import json, re
        capsule = os.path.join(HERE, "..", "nizho-shell", "nizho-capsule", "src", "main.rs")
        with open(capsule) as f:
            ids = re.findall(r'CatalogApp \{[^}]*?id: "([^"]+)"', f.read())
        with open(os.path.join(HERE, "apps.json")) as f:
            listed = {a["id"] for a in json.load(f)}
        self.assertGreaterEqual(len(ids), 10)
        self.assertEqual([i for i in ids if i not in listed], [])

    def test_find_by_name_or_id_ignores_case(self):
        cat = [{"id": "org.videolan.VLC", "name": "VLC", "about": "", "category": "Media"}]
        self.assertEqual(nizho.find("vlc", cat)["id"], "org.videolan.VLC")
        self.assertEqual(nizho.find("ORG.VIDEOLAN.VLC", cat)["name"], "VLC")
        self.assertIsNone(nizho.find("nope", cat))


class RemoveAndUpdate(unittest.TestCase):
    """remove and update, run against a fake flatpak that records what it was asked to do."""

    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self.tmp.cleanup)
        self.log = os.path.join(self.tmp.name, "calls")
        fake = os.path.join(self.tmp.name, "flatpak")
        with open(fake, "w") as f:
            f.write("#!/usr/bin/env python3\nimport json, os, sys\n"
                    "open(os.environ['FAKE_LOG'], 'a').write(json.dumps(sys.argv[1:]) + '\\n')\n"
                    "if sys.argv[1] == 'remote-info':\n"
                    "    sys.stdout.write(os.environ.get('FAKE_METADATA', ''))\n"
                    "sys.exit(int(os.environ.get('FAKE_EXIT', '0')))\n")
        os.chmod(fake, os.stat(fake).st_mode | stat.S_IEXEC)
        env = {"PATH": self.tmp.name + os.pathsep + os.environ["PATH"], "FAKE_LOG": self.log}
        patcher = mock.patch.dict(os.environ, env)
        patcher.start()
        self.addCleanup(patcher.stop)
        catalog = mock.patch.object(nizho, "CATALOG", os.path.join(HERE, "apps.json"))
        catalog.start()
        self.addCleanup(catalog.stop)
        remote = mock.patch.object(nizho, "REMOTE_FILE", FLATHUB_FILE)
        remote.start()
        self.addCleanup(remote.stop)

    def all_calls(self):
        if not os.path.exists(self.log):
            return []
        with open(self.log) as f:
            return [json.loads(l) for l in f]

    def calls(self):
        """What was asked of flatpak, without the one-off check that Flathub is set up."""
        if not os.path.exists(self.log):
            return []
        with open(self.log) as f:
            return [c for c in (json.loads(l) for l in f) if c[0] != "remote-add"]

    def run_main(self, *argv, answer=None, tty=True):
        out, err = io.StringIO(), io.StringIO()
        stdin = mock.Mock(isatty=lambda: tty)
        with redirect_stdout(out), redirect_stderr(err), mock.patch("sys.stdin", stdin), \
                mock.patch("builtins.input", lambda *_: answer if answer is not None else ""):
            try:
                code = nizho.main(list(argv))
            except SystemExit as e:
                code = e.code
        return code, out.getvalue(), err.getvalue()

    def test_remove_asks_first_and_a_no_removes_nothing(self):
        code, out, _ = self.run_main("remove", "org.videolan.VLC", answer="n")
        self.assertEqual(code, 3)
        self.assertEqual(self.calls(), [])
        self.assertIn("Nothing was removed", out)

    def test_remove_after_a_yes_removes_for_the_user_only(self):
        code, _, _ = self.run_main("remove", "org.videolan.VLC", answer="y")
        self.assertEqual(code, 0)
        self.assertEqual(self.calls(), [["uninstall", "--user", "-y", "org.videolan.VLC"]])

    def test_remove_with_yes_does_not_ask(self):
        code, _, _ = self.run_main("remove", "VLC", "--yes", tty=False)
        self.assertEqual(code, 0)
        self.assertEqual(self.calls(), [["uninstall", "--user", "-y", "org.videolan.VLC"]])

    def test_remove_will_not_run_unasked_without_a_terminal(self):
        code, _, err = self.run_main("remove", "VLC", tty=False)
        self.assertNotEqual(code, 0)
        self.assertEqual(self.calls(), [])
        self.assertIn("won't remove without asking", err)

    def test_remove_data_deletes_the_apps_saved_data_too(self):
        self.run_main("remove", "VLC", "--data", "--yes", tty=False)
        self.assertEqual(self.calls(), [["uninstall", "--user", "-y", "--delete-data", "org.videolan.VLC"]])

    def test_a_failed_remove_is_not_reported_as_done(self):
        os.environ["FAKE_EXIT"] = "1"
        code, _, _ = self.run_main("remove", "VLC", "--yes", tty=False)
        self.assertEqual(code, 1)

    def test_update_all_updates_the_users_apps_only(self):
        code, _, _ = self.run_main("update")
        self.assertEqual(code, 0)
        self.assertEqual(self.calls(), [["update", "--user", "-y", "--noninteractive"]])

    def test_update_one_app_updates_just_that_app(self):
        self.run_main("update", "VLC")
        self.assertEqual(self.calls(), [["update", "--user", "-y", "--noninteractive", "org.videolan.VLC"]])

    def test_a_failed_update_is_not_reported_as_done(self):
        os.environ["FAKE_EXIT"] = "1"
        code, _, _ = self.run_main("update")
        self.assertEqual(code, 1)

    def test_update_does_not_take_an_option_as_an_app_name(self):
        code, _, err = self.run_main("update", "--remote=evil")
        self.assertNotEqual(code, 0)
        self.assertEqual(self.calls(), [])

    def test_flathub_is_added_from_the_file_in_the_image_and_never_from_a_web_address(self):
        self.run_main("update")
        self.assertEqual(self.all_calls()[0], ["remote-add", "--user", "--if-not-exists", "flathub", FLATHUB_FILE])
        for call in self.all_calls():
            self.assertEqual([a for a in call if "://" in a], [])

    def test_without_the_file_nothing_is_asked_of_flatpak(self):
        with mock.patch.object(nizho, "REMOTE_FILE", os.path.join(self.tmp.name, "missing.flatpakrepo")):
            code, _, err = self.run_main("update")
        self.assertNotEqual(code, 0)
        self.assertEqual(self.all_calls(), [])
        self.assertIn("missing", err)

    def test_a_failed_add_stops_before_anything_else(self):
        os.environ["FAKE_EXIT"] = "1"
        code, _, err = self.run_main("info", "VLC")
        self.assertNotEqual(code, 0)
        self.assertEqual([c[0] for c in self.all_calls()], ["remote-add"])
        self.assertIn("couldn't add Flathub", err)

    def test_info_reads_from_flathub_and_a_bus_only_app_is_not_called_harmless(self):
        os.environ["FAKE_METADATA"] = "[Session Bus Policy]\norg.freedesktop.Flatpak=talk\n"
        code, out, _ = self.run_main("info", "VLC")
        self.assertEqual(code, 0)
        self.assertEqual(self.calls(), [["remote-info", "--user", "--show-metadata", "flathub", "org.videolan.VLC"]])
        self.assertNotIn("asks for no extra access", out)
        self.assertIn("Broad access:", out)

    def test_install_shows_the_list_then_installs_for_the_user_only(self):
        os.environ["FAKE_METADATA"] = "[Context]\nsockets=system-bus;\n"
        code, out, _ = self.run_main("install", "VLC", answer="y")
        self.assertEqual(code, 0)
        self.assertIn("Talk to every service on the system bus", out)
        self.assertEqual(self.calls()[-1], ["install", "--user", "-y", "--noninteractive", "flathub", "org.videolan.VLC"])

    def test_a_declined_install_installs_nothing(self):
        code, _, _ = self.run_main("install", "VLC", answer="n")
        self.assertEqual(code, 3)
        self.assertEqual([c[0] for c in self.calls()], ["remote-info"])


class FakeGLibError(Exception):
    def __init__(self, code, message):
        super().__init__(message)
        self.code, self.message = code, message

    def matches(self, _domain, code):
        return self.code == code


class FakeOp:
    def __init__(self, ref, download, installed, subpaths=()):
        self.ref, self.download, self.installed, self.subpaths = ref, download, installed, list(subpaths)

    def get_ref(self): return self.ref
    def get_download_size(self): return self.download
    def get_installed_size(self): return self.installed
    def get_subpaths(self): return self.subpaths


class FakeLibflatpak:
    """The part of libflatpak that "size" uses. As in libflatpak, one transaction holds each
    ref once however many apps need it, and adding an installed app raises."""

    RUNTIME = "runtime/org.example.Platform/x86_64/1"
    LOCALE = "runtime/org.example.Platform.Locale/x86_64/1"
    SIZES = {"org.videolan.VLC": (58, 200), "org.gimp.GIMP": (103, 400), "org.signal.Signal": (158, 500)}

    def __init__(self, path, installed=(), offline=False):
        self.path, self.installed, self.offline = path, set(installed), offline
        self.transactions = 0
        lib = self

        class Transaction:
            @staticmethod
            def new_for_installation(_installation):
                lib.transactions += 1
                return Transaction()

            def __init__(self):
                self.refs, self.ready = [], None

            def set_no_interaction(self, _on): pass
            def connect(self, _name, callback): self.ready = callback
            def get_operations(self): return self.ops

            def get_installation(self):
                return SimpleNamespace(get_path=lambda: SimpleNamespace(get_path=lambda: lib.path))

            def add_install(self, _remote, ref, _subpaths):
                if ref.split("/")[1] in lib.installed:
                    raise FakeGLibError(0, "already installed")
                if ref in self.refs:
                    raise FakeGLibError(1, "added twice")
                self.refs.append(ref)

            def run(self, _cancel):
                if lib.offline:
                    raise FakeGLibError(9, "Could not resolve hostname")
                if not self.refs:
                    raise AssertionError("an empty transaction was run")
                self.ops = [FakeOp(lib.RUNTIME, 400, 1000), FakeOp(lib.LOCALE, 300, 900, ["/en"])]
                self.ops += [FakeOp(r, *lib.SIZES[r.split("/")[1]]) for r in self.refs]
                if not self.ready(self):
                    raise FakeGLibError(2, "aborted")

        repository = SimpleNamespace(
            Flatpak=SimpleNamespace(Transaction=Transaction,
                                    Installation=SimpleNamespace(new_user=lambda: None)),
            GLib=SimpleNamespace(Error=FakeGLibError, quark_from_string=lambda name: name))
        self.modules = {"gi": SimpleNamespace(require_version=lambda *_: None, repository=repository),
                        "gi.repository": repository}


class Size(unittest.TestCase):
    """size, run against a fake libflatpak and a fake flatpak."""

    setUp_fake = RemoveAndUpdate.setUp
    run_main = RemoveAndUpdate.run_main
    FREE = 5000 * 4096

    def setUp(self):
        self.setUp_fake()
        self.info_fails = False
        answer = mock.patch.object(nizho, "flatpak", self.flatpak)
        answer.start()
        self.addCleanup(answer.stop)
        disk = mock.patch.object(nizho.os, "statvfs", return_value=SimpleNamespace(f_bavail=5000, f_frsize=4096))
        self.statvfs = disk.start()
        self.addCleanup(disk.stop)

    def flatpak(self, *args, capture=False):
        if args[0] == "remote-info" and self.info_fails:
            return 1, "", "error: Could not resolve hostname\n"
        if args[0] == "remote-info" and "--show-metadata" in args:
            return 0, os.environ["FAKE_METADATA"], ""
        return 0, f"        Ref: app/{args[-1]}/x86_64/stable\n", ""

    def size(self, *args, **lib):
        self.lib = FakeLibflatpak(os.path.join(self.tmp.name, "not", "made", "yet"), **lib)
        with mock.patch.dict("sys.modules", self.lib.modules):
            return self.run_main("size", *args)

    def lines(self, total, apps, needed):
        return f"NIZHO-SIZE {total} {apps}\nNIZHO-DISK {needed} {self.FREE}\n"

    def test_one_app_prints_the_same_size_line_and_then_the_disk_line(self):
        code, out, _ = self.size("VLC")
        self.assertEqual((code, out), (0, self.lines(458, 58, 1200)))
        # The disk asked about is where the installation will be made.
        self.statvfs.assert_called_once_with(self.tmp.name)

    def test_two_apps_count_their_shared_runtime_once(self):
        code, out, _ = self.size("VLC", "org.gimp.GIMP")
        self.assertEqual((code, out), (0, self.lines(400 + 58 + 103, 58 + 103, 1000 + 200 + 400)))
        self.assertEqual(self.lib.transactions, 1)

    def test_an_app_named_twice_is_counted_once(self):
        code, out, _ = self.size("VLC", "org.videolan.VLC")
        self.assertEqual((code, out), (0, self.lines(458, 58, 1200)))

    def test_an_installed_app_is_left_out_and_the_others_are_counted(self):
        code, out, _ = self.size("VLC", "GIMP", "Signal", installed=["org.gimp.GIMP"])
        self.assertEqual((code, out), (0, self.lines(400 + 58 + 158, 58 + 158, 1000 + 200 + 500)))

    def test_only_installed_apps_need_nothing(self):
        code, out, _ = self.size("VLC", "GIMP", installed=["org.videolan.VLC", "org.gimp.GIMP"])
        self.assertEqual((code, out), (0, self.lines(0, 0, 0)))

    def test_no_answer_is_not_a_size_of_nothing(self):
        for break_it in ("info", "transaction"):
            self.info_fails = break_it == "info"
            code, out, err = self.size("VLC", "GIMP", offline=break_it == "transaction")
            self.assertEqual((code, out), (nizho.NO_ANSWER, ""), break_it)
            self.assertIn("Could not resolve hostname", err)

    def test_info_says_by_its_status_whether_flathub_answered(self):
        for message, status in (("error: [6] Couldn't resolve host name", nizho.NO_ANSWER),
                                ("error: [7] Couldn't connect to server", nizho.NO_ANSWER),
                                ("error: GPG verification failed", 1)):
            def answer(*args, capture=False):
                return (1, "", message + "\n") if args[0] == "remote-info" else (0, "", "")
            with mock.patch.object(nizho, "flatpak", answer):
                code, out, err = self.run_main("info", "VLC", "--raw")
            self.assertEqual((code, out), (status, ""), message)

    def test_one_unknown_name_stops_the_whole_question(self):
        code, out, err = self.size("VLC", "nope")
        self.assertEqual((code, out), (1, ""))
        self.assertIn("no app called nope", err)

    def test_info_raw_is_flatpaks_own_text(self):
        os.environ["FAKE_METADATA"] = "[Context]\nshared=network;\ndevices=!all;if:all:!has-input-device;\n"
        code, out, _ = self.run_main("info", "VLC", "--raw")
        self.assertEqual((code, out), (0, os.environ["FAKE_METADATA"]))
        code, out, _ = self.run_main("info", "VLC")
        self.assertIn("Connect to the internet", out)


# Stand-ins for the queue tests. They share a folder, FAKE: installed/ID marks an installed app,
# plan/ID says how its install goes, go/ID lets a waiting install finish, and log records calls.
FAKE_NIZHO = """
import json, os, signal, sys, time
fake = os.environ["FAKE"]
def has(*p): return os.path.exists(os.path.join(fake, *p))
def plan(i):
    try:
        with open(os.path.join(fake, "plan", i)) as f: return json.load(f)
    except OSError: return {}
def touch(*p): open(os.path.join(fake, *p), "w").close()
def say(done, total, step):
    print(f"NIZHO-PROGRESS {done} {total} {step} 2 x", flush=True)
command = sys.argv[1]
if command == "queue":   # the command under test, run as if it were this file, so its children are too
    code = {"__name__": "queue", "__file__": __file__}
    exec(compile(open(REAL).read(), __file__, "exec"), code)
    if has("slowstart"):   # a slow computer: the runner has the lock, and has not read or written its state yet
        start = code["Queue"].__init__
        code["Queue"].__init__ = lambda self, lock: (time.sleep(0.3), start(self, lock))[1]
    sys.exit(code["main"](sys.argv[1:]))
with open(os.path.join(fake, "log"), "a") as f: f.write(" ".join(sys.argv[1:]) + "\\n")
if command == "size":
    while has("slowsize"): time.sleep(0.02)
    if has("nosize"): sys.exit(1)
    apps = sum(plan(i).get("size", 100) for i in sys.argv[2:] if not has("installed", i))
    print(f"NIZHO-SIZE {apps + (0 if has('runtime') else 400)} {apps}")
    sys.exit(0)
app, p = sys.argv[2], plan(sys.argv[2])
with open(os.path.join(fake, "pid." + app), "w") as f: f.write(str(os.getpid()))
if p.get("deaf"): signal.signal(signal.SIGTERM, signal.SIG_IGN)
size, shared = p.get("size", 100), 0 if has("runtime") else 400
total = shared + size
say(0, total, 0); say(0, total, 1)
touch("runtime")
say(shared, total, 2); say(shared + size // 2, total, 2)
while p.get("gate") and not has("go", app): time.sleep(0.02)
if p.get("fail"):
    if p.get("lands"): touch("installed", app)
    print("error: " + p["fail"], file=sys.stderr)
    sys.exit(1)
say(total, total, 2)
touch("installed", app)
"""
FAKE_FLATPAK = """
import os, sys
sys.exit(0 if os.path.exists(os.path.join(os.environ["FAKE"], "installed", sys.argv[-1])) else 1)
"""
FAKE_SYSTEMD_RUN = """
import os, subprocess, sys
fake = os.environ["FAKE"]
with open(os.path.join(fake, "started"), "a") as f: f.write(" ".join(sys.argv[1:]) + "\\n")
if os.path.exists(os.path.join(fake, "nosystemd")):
    sys.exit("Failed to start transient service unit: no")
if os.path.exists(os.path.join(fake, "startsnothing")):
    sys.exit()
command = [sys.executable] + sys.argv[next(i for i, a in enumerate(sys.argv) if i and not a.startswith("--")):]
if os.path.exists(os.path.join(fake, "late")):
    command = ["/bin/sh", "-c", 'sleep 6; exec "$@"', "sh"] + command
p = subprocess.Popen(command, start_new_session=True, stdin=subprocess.DEVNULL,
                     stdout=subprocess.DEVNULL, stderr=open(os.path.join(fake, "errors"), "a"))
with open(os.path.join(fake, "runner"), "w") as f: f.write(str(p.pid))
"""
FAKE_GI = """
import json, os, time
fake = os.environ["FAKE"]
class Bus:
    def call_sync(self, *args):
        with open(os.path.join(fake, "notes"), "a") as f: f.write(json.dumps(args[4][1][3:5]) + "\\n")
        while os.path.exists(os.path.join(fake, "holdnote")): time.sleep(0.02)
class Gio:
    BusType = type("BusType", (), {"SESSION": 1})
    DBusCallFlags = type("DBusCallFlags", (), {"NONE": 0})
    def bus_get_sync(*args): return Bus()
class GLib:
    def Variant(kind, value): return (kind, value)
"""

GIMP, SIGNAL, VLC = "org.gimp.GIMP", "org.signal.Signal", "org.videolan.VLC"
KRITA, OBS = "org.kde.krita", "com.obsproject.Studio"


class Queue(unittest.TestCase):
    """queue, run as real processes against the stand-ins above."""

    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self.tmp.cleanup)
        self.fake = self.tmp.name
        for d in ("bin", "installed", "plan", "go", "gi", "state"):
            os.mkdir(self.path(d))
        real = f"REAL = {os.path.join(HERE, 'nizho-install')!r}\n"
        for name, body in (("bin/flatpak", FAKE_FLATPAK), ("bin/systemd-run", FAKE_SYSTEMD_RUN), ("bin/nizho", real + FAKE_NIZHO)):
            with open(self.path(name), "w") as f:
                f.write(f"#!/bin/sh\n'''exec' {shlex.quote(sys.executable)} \"$0\" \"$@\"\n' '''\n{body}")
            os.chmod(self.path(name), 0o755)
        for name, body in (("gi/__init__.py", ""), ("gi/repository.py", FAKE_GI)):
            with open(self.path(name), "w") as f:
                f.write(body)
        self.env = {"PATH": self.path("bin") + os.pathsep + "/usr/bin:/bin", "FAKE": self.fake, "HOME": self.fake,
                    "XDG_STATE_HOME": self.path("state"),
                    "NIZHO_APPS_CATALOG": os.path.join(HERE, "apps.json"), "PYTHONPATH": self.fake,
                    "PYTHONDONTWRITEBYTECODE": "1"}
        self.addCleanup(self.stop_everything)

    def stop_everything(self):
        for name in os.listdir(self.fake):
            if name == "runner" or name.startswith("pid."):
                with contextlib.suppress(OSError, ValueError):
                    os.killpg(int(self.read(name)), signal.SIGKILL)

    def path(self, *parts):
        return os.path.join(self.fake, *parts)

    def read(self, *parts):
        try:
            with open(self.path(*parts)) as f:
                return f.read()
        except OSError:
            return ""

    def plan(self, app, **how):
        with open(self.path("plan", app), "w") as f:
            json.dump(how, f)

    def go(self, app):
        open(self.path("go", app), "w").close()

    def queue(self, *args):
        return subprocess.run([sys.executable, self.path("bin", "nizho"), "queue", *args],
                              env=self.env, capture_output=True, text=True, timeout=30)

    def ask(self, *args):
        r = self.queue(*args)
        self.assertEqual(r.returncode, 0, r.stderr)

    def file(self, name):
        return self.path("state", "nizho", "first-apps." + name)

    def state(self):
        try:
            with open(self.file("json")) as f:
                return json.load(f)
        except OSError:
            return {"apps": []}

    def states(self):
        return {a["id"]: a["state"] for a in self.state()["apps"]}

    def running(self):
        with open(self.file("lock"), "a") as f:
            try:
                fcntl.flock(f, fcntl.LOCK_EX | fcntl.LOCK_NB)
            except BlockingIOError:
                return True
            return False

    def until(self, what, seconds=15):
        end = time.monotonic() + seconds
        while not what():
            if time.monotonic() > end:   # the raw text: a test may have put a broken state there
                self.fail(f"waited for too long: {self.read('state', 'nizho', 'first-apps.json')} {self.read('errors')}")
            time.sleep(0.02)

    def finish(self):
        self.until(lambda: not self.running())
        self.assertEqual(self.read("errors"), "")
        return self.state()

    def halfway(self, app, at):
        self.until(lambda: any(a["id"] == app and a["done"] == at for a in self.state()["apps"]))

    def notes(self):
        return [json.loads(line) for line in self.read("notes").splitlines()]

    def installs(self):
        return [line.split()[1] for line in self.read("log").splitlines() if line.startswith("install ")]

    def test_three_apps_in_the_order_picked_and_the_sum_ends_at_the_total(self):
        self.plan(VLC, size=50)
        self.ask("Signal", "VLC", "GIMP")
        state = self.finish()
        self.assertEqual(self.installs(), [SIGNAL, VLC, GIMP])
        self.assertEqual(self.states(), {SIGNAL: "ready", VLC: "ready", GIMP: "ready"})
        self.assertEqual((state["done"], state["total"]), (650, 650))
        self.assertEqual([a["done"] for a in state["apps"]], [500, 50, 100])
        self.assertEqual(os.stat(self.file("json")).st_mode & 0o777, 0o600)
        self.assertIn("--user --collect --quiet --unit=nizho-first-apps", self.read("started"))
        self.assertIn("--setenv=LC_ALL=C.UTF-8", self.read("started"))

    def test_a_failure_in_the_middle_does_not_stop_the_others(self):
        self.plan(SIGNAL, fail="While pulling: Could not connect to 127.0.0.1: Connection refused")
        self.ask(GIMP, SIGNAL, VLC)
        state = self.finish()
        self.assertEqual(self.states(), {GIMP: "ready", SIGNAL: "failed", VLC: "ready"})
        failed = state["apps"][1]
        self.assertEqual((failed["reason"], failed["done"]), ("network", 0))
        self.assertIn("Connection refused", failed["message"])
        self.assertEqual(state["done"], state["total"])

    def test_stopping_the_running_app_goes_on_with_the_next_and_the_sum_follows(self):
        self.plan(GIMP, gate=True)
        self.plan(SIGNAL, size=200, gate=True)
        self.plan(VLC, size=50)
        self.ask(GIMP, SIGNAL, VLC)
        self.halfway(GIMP, 450)
        self.assertEqual((self.state()["done"], self.state()["total"]), (450, 750))
        self.ask("--stop", "GIMP")
        self.halfway(SIGNAL, 100)
        # GIMP's finished part, the shared one, stays counted; its half download does not.
        self.until(lambda: self.state()["total"] == 650)
        self.assertEqual((self.states()[GIMP], self.state()["done"]), ("stopped", 500))
        self.go(SIGNAL)
        state = self.finish()
        self.assertEqual((state["done"], state["total"]), (650, 650))
        self.assertEqual(self.states(), {GIMP: "stopped", SIGNAL: "ready", VLC: "ready"})

    def test_the_next_app_does_not_wait_for_a_new_size_after_stop(self):
        self.plan(GIMP, gate=True)
        self.ask(GIMP, VLC)
        self.halfway(GIMP, 450)
        open(self.path("slowsize"), "w").close()
        self.ask("--stop", GIMP)
        self.until(lambda: self.states()[VLC] == "ready", 5)
        self.finish()

    def test_stopping_an_app_that_waits_and_one_that_hangs(self):
        self.plan(GIMP, gate=True, deaf=True)
        self.ask(GIMP, SIGNAL, VLC)
        self.halfway(GIMP, 450)
        self.ask("--stop", SIGNAL)
        self.until(lambda: self.states()[SIGNAL] == "stopped")
        self.until(lambda: self.state()["total"] == 600)
        start = time.monotonic()
        self.ask("--stop", GIMP)   # silent, and it ignores being asked to end
        self.until(lambda: self.states()[GIMP] == "stopped", 6)
        self.assertLess(time.monotonic() - start, 4)
        self.finish()
        self.assertEqual(self.states(), {GIMP: "stopped", SIGNAL: "stopped", VLC: "ready"})
        self.assertEqual(self.installs(), [GIMP, VLC])

    def test_adding_while_it_runs_and_trying_a_failed_one_again(self):
        self.plan(GIMP, fail="No space left on device")
        self.plan(SIGNAL, gate=True)
        self.ask(GIMP, SIGNAL)
        self.halfway(SIGNAL, 50)
        self.assertEqual(self.state()["apps"][0]["reason"], "space")
        self.plan(GIMP)
        self.ask(VLC)
        self.ask(GIMP)
        self.until(lambda: self.states().get(VLC) == "waiting" and self.states()[GIMP] == "waiting")
        self.until(lambda: self.state()["total"] == 700)
        self.go(SIGNAL)
        state = self.finish()
        self.assertEqual(set(self.states().values()), {"ready"})
        self.assertEqual((state["done"], state["total"]), (700, 700))
        self.assertEqual(len(self.read("started").splitlines()), 1)

    def test_a_request_at_the_very_last_moment_is_not_lost(self):
        open(self.path("holdnote"), "w").close()
        self.ask(GIMP)
        self.until(lambda: self.notes())
        self.ask(VLC)
        os.remove(self.path("holdnote"))
        self.finish()
        self.assertEqual(self.states(), {GIMP: "ready", VLC: "ready"})
        self.assertEqual(len(self.read("started").splitlines()), 1)

    def test_two_starts_at_the_same_time_make_one_queue_with_all_apps(self):
        command = [sys.executable, self.path("bin", "nizho"), "queue"]
        asking = [subprocess.Popen([*command, app], env=self.env) for app in (GIMP, VLC, SIGNAL)]
        self.assertEqual([p.wait(30) for p in asking], [0, 0, 0])
        self.finish()
        self.assertEqual(self.states(), {GIMP: "ready", VLC: "ready", SIGNAL: "ready"})
        self.assertEqual(len(self.read("started").splitlines()), 1)

    def test_after_a_killed_runner_the_lock_is_free_and_asking_again_finishes(self):
        self.plan(GIMP, gate=True)
        self.ask(GIMP, VLC)
        self.halfway(GIMP, 450)
        self.stop_everything()   # the service's processes end together
        self.until(lambda: not self.running())
        self.assertEqual(self.states(), {GIMP: "downloading", VLC: "waiting"})
        self.go(GIMP)
        self.ask(GIMP, VLC)
        self.until(lambda: set(self.states().values()) == {"ready"})
        self.finish()

    def test_when_the_service_cannot_start_nothing_is_left_asked(self):
        open(self.path("nosystemd"), "w").close()
        r = self.queue(GIMP)
        self.assertEqual(r.returncode, 1)
        self.assertIn("couldn't start installing", r.stderr)
        with open(self.file("requests")) as f:
            self.assertEqual(f.read(), "")
        self.assertGreater(len(self.read("started").splitlines()), 1)

    def test_a_start_that_is_not_seen_is_an_error_and_leaves_nothing_asked(self):
        open(self.path("startsnothing"), "w").close()
        r = self.queue(GIMP)
        self.assertEqual(r.returncode, 1)
        self.assertIn("it did not start in time", r.stderr)
        with open(self.file("requests")) as f:
            self.assertEqual(f.read(), "")

    def test_a_service_that_starts_late_gets_the_whole_request(self):
        open(self.path("late"), "w").close()
        self.ask(GIMP, VLC)
        self.finish()
        self.assertEqual(self.states(), {GIMP: "ready", VLC: "ready"})

    def test_a_state_file_that_cannot_be_written_does_not_end_the_service(self):
        os.makedirs(self.file("json.new"))   # a folder where the new file would go
        self.ask(GIMP, VLC)
        self.finish()
        self.assertEqual(self.installs(), [GIMP, VLC])
        self.assertEqual(self.state(), {"apps": []})

    def test_without_a_size_answer_the_total_is_unknown_and_installing_goes_on(self):
        open(self.path("nosize"), "w").close()
        self.plan(GIMP, gate=True)
        self.ask(GIMP, VLC)
        self.halfway(GIMP, 450)
        self.assertIsNone(self.state()["total"])
        self.go(GIMP)
        self.finish()
        self.assertEqual(set(self.states().values()), {"ready"})

    def test_an_installed_app_is_ready_whatever_the_install_said(self):
        open(self.path("installed", GIMP), "w").close()
        self.plan(VLC, fail="something odd", lands=True)
        self.ask(GIMP, VLC)
        self.finish()
        self.assertEqual(self.states(), {GIMP: "ready", VLC: "ready"})
        self.assertEqual(self.installs(), [VLC])

    def test_the_notification_at_the_end(self):
        cases = (
            ({}, [GIMP, VLC, SIGNAL], ["3 apps are ready", "You can open GIMP, VLC and Signal now."]),
            ({}, [GIMP], ["GIMP is ready", "You can open it now."]),
            ({GIMP: "x"}, [GIMP, VLC, SIGNAL], ["2 apps are ready", "GIMP was not installed. Open App Library to try again."]),
            ({GIMP: "x"}, [GIMP, VLC], ["VLC is ready", "GIMP was not installed. Open App Library to try again."]),
            ({GIMP: "x"}, [GIMP], ["No app was installed", "Open App Library to try again."]),
            ({}, [GIMP, VLC, SIGNAL, KRITA], ["4 apps are ready", "You can open them now."]),
            ({GIMP: "x", VLC: "x"}, [GIMP, VLC, SIGNAL],
             ["Signal is ready", "GIMP and VLC were not installed. Open App Library to try again."]),
            ({GIMP: "x", VLC: "x", KRITA: "x"}, [GIMP, VLC, KRITA, SIGNAL],
             ["Signal is ready", "3 apps were not installed. Open App Library to try again."]),
            ({GIMP: "x", VLC: "x", KRITA: "x", OBS: "x"}, [GIMP, VLC, KRITA, OBS, SIGNAL],
             ["Signal is ready", "4 apps were not installed. Open App Library to try again."]),
        )
        for fails, apps, said in cases:
            for folder in ("installed", "plan"):
                for name in os.listdir(self.path(folder)):
                    os.remove(self.path(folder, name))
            for app, message in fails.items():
                self.plan(app, fail=message)
            with contextlib.suppress(OSError):
                os.remove(self.path("notes"))
                os.remove(self.file("json"))
            self.ask(*apps)
            self.finish()
            self.assertEqual(self.notes(), [said])

    def test_an_app_name_gives_the_notification_no_form_of_its_own(self):
        """The desktop reads <b> and <img> in the text. The names come from the app source."""
        name, shown = '<b>A</b> <img src="x.png"/> R&D', '&lt;b&gt;A&lt;/b&gt; &lt;img src="x.png"/&gt; R&amp;D'
        self.assertEqual(nizho._notification(["VLC"], [name])[1], f"{shown} was not installed. Open App Library to try again.")
        self.assertEqual(nizho._notification(["VLC", name], [])[1], f"You can open VLC and {shown} now.")

    def test_no_notification_for_only_stopped_or_while_the_window_shows_the_rows(self):
        self.plan(GIMP, gate=True)
        self.ask(GIMP)
        self.halfway(GIMP, 450)
        self.ask("--stop", GIMP)
        self.finish()
        self.assertEqual(self.notes(), [])
        with open(self.file("window"), "a") as window:
            fcntl.flock(window, fcntl.LOCK_SH)
            self.ask(VLC)
            self.finish()
        self.assertEqual((self.states()[VLC], self.notes()), ("ready", []))

    def test_a_broken_state_file_and_a_strangers_request_are_left_aside(self):
        os.makedirs(self.path("state", "nizho"))
        open(self.path("slowstart"), "w").close()
        for broken in ("{", "[]", '{"apps": [1]}', '{"apps": [{"id": "org.gimp.GIMP"}]}'):
            with open(self.file("json"), "w") as f:
                f.write(broken)
            self.ask(VLC)
            self.finish()
            self.assertEqual(self.states(), {VLC: "ready"}, broken)
            os.remove(self.path("installed", VLC))
        self.plan(GIMP, gate=True)
        self.ask(GIMP)
        self.halfway(GIMP, 50)
        with open(self.file("requests"), "a") as f:
            f.write("add org.evil.App\nremove org.videolan.VLC\nadd\n")
        self.go(GIMP)
        self.finish()
        self.assertEqual(self.states(), {GIMP: "ready"})

    def test_only_listed_apps_can_be_asked_for_and_stop_needs_a_queue(self):
        r = self.queue(GIMP, "org.evil.App")
        self.assertEqual((r.returncode, self.read("started")), (1, ""))
        for args in ((), ("--any",), ("--stop",), ("--stop", GIMP), ("--stop", GIMP, VLC)):
            self.assertEqual(self.queue(*args).returncode, 1, args)
        self.assertIn("nothing is being installed", self.queue("--stop", GIMP).stderr)

    def test_why_an_install_failed(self):
        # The first three are what Flatpak 1.18.1 said in the real run against a test repository.
        for message, why in (("error: While pulling runtime/org.example.Platform/x86_64/1 from remote flathub: While fetching "
                              "http://127.0.0.1:8765/objects/23/39.filez: [7] Could not connect to server", "network"),
                             ("nizho: couldn't read org.signal.Signal on Flathub: error: Unable to load summary from remote flathub: "
                              "While fetching http://127.0.0.1:8765/summary.idx: [7] Could not connect to server", "network"),
                             ("error: While pulling runtime/org.example.Platform/x86_64/1 from remote flathub: Writing content object: "
                              "min-free-space-size 9216000MB would be exceeded, at least 4.1\xa0kB requested", "space"),
                             ("error: No space left on device", "space"), ("min-free-space-size 500MB would be exceeded", "space"),
                             ("error: While fetching: [6] Could not resolve hostname", "network"),
                             ("nizho: Flathub didn't answer in time.", "network"), ("error: GPG verification failed", "other"), ("", "other")):
            self.assertEqual(nizho._reason(message), why, message)


class FirstApps(unittest.TestCase):
    """The twelve apps of the first window, their icons and the licences that go with them."""

    ORDER = ["org.videolan.VLC", "org.gimp.GIMP", "org.kde.krita", "org.inkscape.Inkscape", "com.obsproject.Studio", "com.usebottles.bottles",
             "com.vscodium.codium", "com.github.jeromerobert.pdfarranger", "org.keepassxc.KeePassXC", "org.audacityteam.Audacity",
             "com.github.johnfactotum.Foliate", "com.github.xournalpp.xournalpp"]
    ICONS = os.path.join(HERE, "first-apps-icons")
    LICENCES = os.path.join(HERE, "first-apps-licences")
    TEXTS = {"GPL-2.0-or-later": "GPL-2.0.txt", "GPL-3.0-only": "GPL-3.0.txt", "GPL-3.0-or-later": "GPL-3.0.txt",
             "LGPL-2.0-only": "LGPL-2.0.txt", "CC-BY-SA-4.0": "CC-BY-SA-4.0.txt", "MIT": "VSCodium-MIT.txt"}

    def read(self, *path):
        with open(os.path.join(HERE, *path), encoding="utf-8") as f:
            return json.load(f)

    def test_twelve_listed_apps_in_order_with_a_short_purpose(self):
        first = self.read("first-apps.json")
        self.assertEqual([a["id"] for a in first], self.ORDER)
        listed = {a["id"] for a in self.read("apps.json")}
        self.assertEqual([i for i in self.ORDER if i not in listed], [])
        banned = re.compile(r"full compatib|fully compatible|100%|drop-in|perfect|identical|exactly like|best |free of|secure|safe|private|protect", re.I)
        for a in first:
            self.assertEqual(set(a) - {"note"}, {"id", "purpose", "icon"})
            self.assertLessEqual(len(a["purpose"]), 15, a["id"])  # longer is cut off in the tile
            self.assertFalse(a["purpose"].endswith("."), a["id"])
            self.assertIsNone(banned.search(a["purpose"]), a["id"])

    def test_writing_on_pdfs_stands_where_internet_radio_stood(self):
        last = self.read("first-apps.json")[-1]
        self.assertEqual((last["id"], last["purpose"]), ("com.github.xournalpp.xournalpp", "Write on PDFs"))
        # Shortwave stays in the catalogue, and nothing of its icon is shipped.
        self.assertIn("de.haeckerfelix.Shortwave", {a["id"] for a in self.read("apps.json")})
        with open(os.path.join(HERE, "..", "NOTICE.md")) as f:
            notice = f.read()
        self.assertNotIn("Shortwave", notice)
        self.assertIn("Xournal++", notice)

    def test_under_vscodium_stands_where_the_languages_are(self):
        noted = {a["id"]: a["note"] for a in self.read("first-apps.json") if "note" in a}
        self.assertEqual(noted, {"com.vscodium.codium": "For Node, Python or Rust: Settings, Developer tools."})
        # The page it names is one Settings has.
        with open(os.path.join(HERE, "..", "nizho-shell", "nizho-settings", "src", "main.rs")) as f:
            self.assertIn('Page { name: "Developer tools",', f.read())

    def test_every_icon_has_one_source_line_its_checksum_and_a_licence(self):
        icons = [a["icon"] for a in self.read("first-apps.json") if a["icon"]]
        sources = self.read("first-apps-icons", "sources.json")
        self.assertEqual(sorted(s["file"] for s in sources), sorted(icons))
        self.assertEqual(sorted(os.listdir(self.ICONS)), sorted(icons + ["sources.json"]))
        for a in self.read("first-apps.json"):
            if a["icon"]:
                self.assertEqual(os.path.splitext(a["icon"])[0], a["id"])
        for s in sources:
            with open(os.path.join(self.ICONS, s["file"]), "rb") as f:
                self.assertEqual(hashlib.sha256(f.read()).hexdigest(), s["sha256"], s["file"])
            self.assertRegex(s["commit"], r"^[0-9a-f]{40}$")
            self.assertTrue(all(s[k] for k in ("repository", "path", "stated")), s["file"])
            for licence in s["licence"].split(" and "):
                self.assertIn(licence, self.TEXTS, s["file"])
                self.assertGreater(os.path.getsize(os.path.join(self.LICENCES, self.TEXTS[licence])), 500, licence)

    def test_the_icons_are_plain_pictures_and_small(self):
        for name in os.listdir(self.ICONS):
            with open(os.path.join(self.ICONS, name), "rb") as f:
                data = f.read()
            if name.endswith(".png"):
                self.assertEqual(data[:8], b"\x89PNG\r\n\x1a\n", name)
                self.assertGreaterEqual(min(struct.unpack(">II", data[16:24])), 128, name)
            elif name.endswith(".svg"):
                text = data.decode()
                self.assertIsNone(re.search(r"<script|<image|<foreignObject|<!ENTITY|@import|\son\w+\s*=", text, re.I), name)
                for target in re.findall(r"""(?:\shref|xlink:href)\s*=\s*["']([^"']*)|url\(\s*["']?([^)"']*)""", text):
                    self.assertTrue("".join(target).startswith("#"), f"{name}: {target}")
        self.assertLess(sum(os.path.getsize(os.path.join(self.ICONS, n)) for n in os.listdir(self.ICONS)), 400_000)

    def test_the_image_gets_the_list_the_icons_and_the_licences(self):
        with open(os.path.join(HERE, "..", "Containerfile")) as f:
            image = f.read()
        for line in ("COPY apps/first-apps.json /usr/share/nizho/first-apps.json", "COPY apps/first-apps-icons/ /usr/share/nizho/first-apps-icons/",
                     "COPY apps/first-apps-licences/ /usr/share/licenses/nizho-first-apps/"):
            self.assertIn(line + "\n", image)


class ShippedRemote(unittest.TestCase):
    """The Flathub description the image ships is the one whose checksum the build checks."""

    def test_the_file_matches_its_recorded_checksum(self):
        import hashlib
        with open(FLATHUB_FILE, "rb") as f:
            digest = hashlib.sha256(f.read()).hexdigest()
        with open(os.path.join(os.path.dirname(FLATHUB_FILE), "flathub.sha256")) as f:
            self.assertEqual(f.read().split(), [digest, "flathub.flatpakrepo"])

    def test_the_file_names_flathub_and_carries_a_signing_key(self):
        import configparser
        cp = configparser.ConfigParser(interpolation=None)
        cp.read(FLATHUB_FILE)
        self.assertEqual(cp["Flatpak Repo"]["Url"], "https://dl.flathub.org/repo/")
        self.assertGreater(len(cp["Flatpak Repo"]["GPGKey"]), 1000)

    def test_the_image_puts_the_file_where_the_command_reads_it(self):
        with open(os.path.join(HERE, "..", "Containerfile")) as f:
            self.assertIn(f"COPY integrations/archon/flathub.flatpakrepo {nizho.REMOTE_FILE}\n", f.read())

    def test_the_command_holds_no_web_address_for_the_remote(self):
        with open(os.path.join(HERE, "nizho-install")) as f:
            self.assertNotIn("://", f.read())



class DownloadLanguages(unittest.TestCase):
    """Flatpak fetches every translation under a C locale; nizho picks the system language."""

    def run_with(self, env, conf=None):
        with tempfile.TemporaryDirectory() as d:
            path = os.path.join(d, "locale.conf")
            if conf is not None:
                with open(path, "w") as f:
                    f.write(conf)
            with mock.patch.dict(os.environ, env, clear=True), mock.patch.object(nizho, "LOCALE_CONF", path):
                nizho.download_languages()
                return os.environ.get("LANGUAGE")

    def test_a_c_locale_takes_the_system_language(self):
        self.assertEqual(self.run_with({"LC_ALL": "C"}, 'LANG="ta_IN.UTF-8"\n'), "ta_IN")

    def test_no_system_language_means_english(self):
        self.assertEqual(self.run_with({"LC_ALL": "C"}, "# fallback\nLANG=C.UTF-8\n"), "en")
        self.assertEqual(self.run_with({}), "en")

    def test_a_real_locale_is_left_alone(self):
        self.assertIsNone(self.run_with({"LANG": "de_DE.UTF-8"}, 'LANG="ta_IN.UTF-8"\n'))
        self.assertEqual(self.run_with({"LC_ALL": "C", "LANGUAGE": "fr"}, 'LANG="ta_IN.UTF-8"\n'), "fr")


class ExpectedSize(unittest.TestCase):
    class Op:
        def __init__(self, ref, size, subpaths=()):
            self.ref, self.size, self.subpaths = ref, size, list(subpaths)
        def get_ref(self): return self.ref
        def get_download_size(self): return self.size
        def get_subpaths(self): return self.subpaths

    def test_translations_for_a_few_languages_are_not_counted_in_full(self):
        self.assertEqual(nizho._expected(self.Op("runtime/org.gnome.Platform.Locale/x86_64/50", 386990548, ["/en"])), 0)

    def test_everything_else_counts_what_flathub_states(self):
        self.assertEqual(nizho._expected(self.Op("runtime/org.gnome.Platform.Locale/x86_64/50", 386990548)), 386990548)
        self.assertEqual(nizho._expected(self.Op("runtime/org.gnome.Platform/x86_64/50", 421295676, ["/x"])), 421295676)
        self.assertEqual(nizho._expected(self.Op("app/com.visualstudio.code/x86_64/stable", 271148767)), 271148767)

if __name__ == "__main__":
    unittest.main()
