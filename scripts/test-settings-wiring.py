#!/usr/bin/env python3
"""Every name the settings and dashboard code uses has another side in this tree. Offline and unprivileged.

    python3 -I scripts/test-settings-wiring.py

A button can look right and reach nothing: a helper under another path, a method with another name, a word the
helper does not know. This reads the Rust code of nizho-settings and nizho-dashboard and the QML and KWin scripts of
the desktop, and looks for the other side of each name: programs, helpers and their words, polkit actions, systemd
units, our own D-Bus services with members and arguments, files, and the pages the links lead to. Names that belong to
Plasma, NetworkManager and others cannot be checked here: they stand in short lists below, so that a new one is
looked at by a person before it is added. What the image really contains needs an image: a step for the test machine.
"""
import re
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
SHELL = ROOT / "nizho-shell"
SETTINGS = SHELL / "nizho-settings/src"
CONTAINERFILE = (ROOT / "Containerfile").read_text()


def without_tests(text):
    """Rust code without its test modules and its comment lines."""
    text = re.sub(r"(?ms)^#\[cfg\(test\)\]\n(?:#\[[^\n]*\]\n)*(?:pub )?mod \w+ \{\n.*?^\}\n", "", text)
    return re.sub(r"(?m)^\s*//.*$", "", text)


CODE = {str(p.relative_to(SHELL)): without_tests(p.read_text())
        for d in ("nizho-settings", "nizho-dashboard") for p in sorted((SHELL / d / "src").glob("*.rs"))}
ALL = "\n".join(CODE.values())
SCRIPTS = {str(p.relative_to(ROOT)): re.sub(r"(?m)^\s*//.*$", "", p.read_text())
           for end in ("*.qml", "*.js") for p in sorted((ROOT / "desktop").rglob(end)) if "tests" not in p.parts}

# Programs of others: name -> what brings it. "kde" is the desktop group of the image, "base" the Fedora base.
FOREIGN_PROGRAMS = {
    "busctl": "base", "dbus-send": "base", "getent": "base", "git": "base", "hostname": "base", "kcmshell6": "kde", "konsole": "kde",
    "kreadconfig6": "kde", "kwriteconfig6": "kde", "nmcli": "base", "pgrep": "base", "pkexec": "base", "pkill": "base",
    "plasma-apply-wallpaperimage": "kde", "setsid": "base", "sh": "base", "systemctl": "base", "systemd-detect-virt": "base",
    "timeout": "base", "vara": "/usr/bin/vara", "xdg-open": "kde",
}
# What only the other programs of nizho-shell start.
FOREIGN_ELSEWHERE = {"date": "base", "firewall-cmd": "base", "flatpak": "base", "journalctl": "base", "kscreen-doctor": "kde",
                     "pw-dump": "base", "sudo": "base"}
# In the image only when a build asks for it; the code that starts it looks for the file first.
ONLY_ON_REQUEST = {"/usr/libexec/nizho-send-quick"}
# Plasma's settings pages. Each was found among the modules of an installed Plasma 6.
MODULES = {
    "kcm_access", "kcm_autostart", "kcm_clock", "kcm_componentchooser", "kcm_fonts", "kcm_keyboard", "kcm_keys", "kcm_kscreen",
    "kcm_mouse", "kcm_networkmanagement", "kcm_notifications", "kcm_powerdevilprofilesconfig", "kcm_printer_manager",
    "kcm_regionandlang", "kcm_screenlocker", "kcm_touchpad", "kcm_users",
}
# D-Bus names of others, as the code writes them.
FOREIGN_BUS = {
    "org.fcitx.Fcitx5", "org.fcitx.Fcitx.Controller1", "org.freedesktop.DBus", "org.freedesktop.DBus.Properties", "org.freedesktop.DBus.Properties.Set",
    "org.freedesktop.NetworkManager", "org.freedesktop.NetworkManager.Device", "org.freedesktop.NetworkManager.Device.Wired",
    "org.freedesktop.NetworkManager.Device.Wireless", "org.freedesktop.UPower", "org.freedesktop.UPower.Device",
    "org.freedesktop.login1", "org.freedesktop.login1.Manager", "org.kde.KWin", "org.kde.KWin.InputDevice",
    "org.kde.KWin.InputDeviceManager", "org.kde.KWin.reconfigure", "org.kde.Solid.PowerManagement",
    "org.kde.Solid.PowerManagement.refreshStatus", "org.kde.krunner1", "org.kde.screensaver", "org.kde.screensaver.configure",
    # Wallpaper plugins, containments and a file name, not bus names.
    "org.kde.color", "org.kde.desktopcontainment", "org.kde.image", "org.kde.kdeconnect.daemon.desktop",
    "org.kde.plasma.folder", "org.kde.slideshow",
}
# helper -> the words Settings gives it, each with the piece of code that does.
WORDS = {
    "system/nizho-remote-login": [("home.rs", '"on"'), ("home.rs", '"off"')],
    "system/nizho-phone-link": [("phone.rs", '"on"'), ("phone.rs", '"off"')],
    "system/nizho-home-network": [("home.rs", '"list"'), ("home.rs", '"set"')],
    "system/nizho-sign-in": [("sign_in.rs", '"auto"'), ("sign_in.rs", '"ask"'), ("sign_in.rs", '"status"')],
    "system/nizho-crest-switch": [("desktop.rs", '"status"'), ("desktop.rs", '"on"'), ("desktop.rs", '"off"')],
    "system/nizho-dock-switch": [("dock.rs", '"status"'), ("dock.rs", '"position"'), ("dock.rs", '"size"'), ("dock.rs", '"hide"'), ("dock.rs", '"style"'), ("dock.rs", '"restart"'),
                                 ("dock.rs", '"--wait"'), ("dock.rs", '"ribbon"'), ("dock.rs", '"classic"')],
    "system/nizho-wallpaper": [("main.rs", '"place"'), ("main.rs", '"set"'), ("main.rs", '"clear"'), ("main.rs", '"reveal"'),
                               ("main.rs", '"apply"'), ("main.rs", '"--force"'), ("main.rs", '"pick"'), ("lock_row.rs", '"lock"'),
                               ("lock_row.rs", '"desktop"'), ("lock_row.rs", '"follow"'), ("lock_row.rs", '"own"')],
    "system/nizho-apply-look": [("style.rs", '"--style"'), ("main.rs", '"light"'), ("main.rs", '"dark"')],
    "system/nizho-dev": [("devtools.rs", '"status"'), ("devtools.rs", '"--json"')],
    "backup/nizho-backup": [("backup.rs", f'"{w}"') for w in ("status", "open", "setup", "now", "restore", "unlock", "snapshots", "ls",
                                                             "--json", "--from", "--to", "--snapshot")],
}


def installed(path):
    """The file of this tree that the image has at `path`; None when nothing brings it."""
    name, folder = path.rsplit("/", 1)[1], path.rsplit("/", 1)[0] + "/"
    for link in re.finditer(r"ln -s (\S+) " + re.escape(path) + r"(?=\s|$)", CONTAINERFILE):
        return installed(str((Path(folder) / link[1]).as_posix()) if "/" not in link[1] else re.sub(r"^\.\./", "/usr/", link[1]))
    for m in re.finditer(r"(?m)^COPY ((?:[^\n]|\\\n)+)", CONTAINERFILE):
        parts = m[1].replace("\\\n", " ").split()
        sources, to = [p for p in parts[:-1] if not p.startswith("--")], parts[-1]
        built = any(p.startswith("--from=") for p in parts)
        for source in sources:
            if to == path or (to == folder and source.rsplit("/", 1)[-1] == name):
                if not built:
                    return ROOT / source if (ROOT / source).is_file() else None
                crate = source.rsplit("/", 1)[-1]
                for toml in (SHELL / crate / "Cargo.toml", ROOT / crate / "Cargo.toml"):
                    if toml.is_file():
                        return toml
    built = re.search(r"install -D (?:-m \d+ )?(\S+) /out/\w[\w-]*" + re.escape(path) + r"(?=[\s'])", CONTAINERFILE)
    if built and list((ROOT / "desktop").glob(f"**/{name}")):
        return ROOT / "desktop"
    return None


def programs(text):
    """The programs a piece of Rust starts, by name or by path."""
    found = set(re.findall(r'Command::new\("([^"]+)"\)', text))
    found |= set(re.findall(r'open_app\([^;]*?&\["([^"]+)"', text))
    found |= set(re.findall(r'run_ok\("([^"]+)"', text))
    found |= set(re.findall(r'(?:\["\d+", |\.arg\("\d+"\)\.arg\()"([^"\d][^"]*)"', text))
    return found


def pascal(name):
    return "".join(w.capitalize() for w in name.split("_"))


def arguments(text):
    """How many arguments a Rust method takes from the bus: not self, and not what zbus adds."""
    depth, parts = 0, [""]
    for c in re.sub(r"\s+", " ", text):
        depth += (c in "<([") - (c in ">)]")
        if c == "," and depth == 0:
            parts.append("")
        else:
            parts[-1] += c
    return len([p for p in map(str.strip, parts) if p and not p.endswith("self") and "#[zbus(" not in p])


def rust_members(text, interface):
    """Member -> (kind, arguments) of one zbus interface."""
    start = re.search(r'interface\(name = "' + re.escape(interface) + r'"\)\]', text)
    if not start:
        return {}
    body = text[start.end():].split("\n}\n", 1)[0]
    out = {}
    for m in re.finditer(r"\n    ((?:(?://[^\n]*|#\[[^\n]*\])\n    )*)(?:pub )?(?:async )?fn (\w+)\((.*?)\)(?: ->[^{]*)? \{", body, re.S):
        named = re.search(r'name = "(\w+)"', m[1])
        if "zbus(property" in m[1]:
            if m[2].startswith("set_"):
                out[pascal(m[2][4:])] = ("write", 0)
            else:
                out.setdefault(named[1] if named else pascal(m[2]), ("read", 0))
        elif "zbus(signal" not in m[1]:
            out[named[1] if named else pascal(m[2])] = ("method", arguments(m[3]))
    return out


def xml_members(text, interface):
    body = text.split(f'<interface name="{interface}">', 1)[1].split("</interface>", 1)[0]
    out = {m[1]: ("write" if "write" in m[2] else "read", 0) for m in re.finditer(r'<property name="(\w+)"[^>]*access="(\w+)"', body)}
    for m in re.finditer(r'<method name="(\w+)"(?:/>|>(.*?)</method>)', body, re.S):
        out[m[1]] = ("method", (m[2] or "").count('direction="in"'))
    return out


def qt_members(text):
    out = {m: ("read", 0) for m in re.findall(r"Q_PROPERTY\(\w+ (\w+) READ", text)}
    for m in re.finditer(r"Q_SCRIPTABLE \w+ (\w+)\(([^)]*)\)", text):
        out[m[1]] = ("method", len([a for a in m[2].split(",") if a.strip()]))
    return out


def read(path):
    return (ROOT / path).read_text()


SERVICES = {
    "org.nizho.nizhod": ("/org/nizho/nizhod", rust_members(read("nizhod/src/ipc/interface.rs"), "org.nizho.nizhod")),
    "org.nizho.pulse": ("/org/nizho/pulse", rust_members(read("nizho-pulse/src/ipc.rs"), "org.nizho.pulse")),
    "org.nizho.Priority": ("/org/nizho/Priority", rust_members(read("nizho-shell/nizho-priority/src/main.rs"), "org.nizho.Priority")),
    "org.nizho.Meeting1": ("/org/nizho/Meeting1", rust_members(read("nizho-shell/nizho-meeting/src/main.rs"), "org.nizho.Meeting1")),
    "org.nizho.Hotspot1": ("/org/nizho/Hotspot", rust_members(read("nizho-shell/nizho-hotspot/src/service.rs"), "org.nizho.Hotspot1")),
    "org.nizho.PrivacyIndicator": ("/org/nizho/PrivacyIndicator",
                                   xml_members(read("nizho-shell/nizho-privacy-dots/src/main.rs"), "org.nizho.PrivacyIndicator")),
    "org.nizho.Crest": ("/Crest", qt_members(read("desktop/nizho-crest/main.cpp"))),
    "org.nizho.RibbonDock": ("/", qt_members(read("desktop/nizho-ribbon-dock/main.cpp"))),
}
# Names of ours that are not a service somebody calls: application ids and what a program tells itself.
OWN_IDS = {"org.nizho.dashboard", "org.nizho.settings"}
# Where each service puts itself on the bus.
SERVED = {
    "org.nizho.nizhod": "nizhod/src/main.rs", "org.nizho.pulse": "nizho-pulse/src/bin/pulsed.rs", "org.nizho.Priority": "nizho-shell/nizho-priority/src/main.rs",
    "org.nizho.Meeting1": "nizho-shell/nizho-meeting/src/main.rs", "org.nizho.Hotspot1": "nizho-shell/nizho-hotspot/src/service.rs",
    "org.nizho.PrivacyIndicator": "nizho-shell/nizho-privacy-dots/src/main.rs", "org.nizho.Crest": "desktop/nizho-crest/main.cpp",
    "org.nizho.RibbonDock": "desktop/nizho-ribbon-dock/main.cpp",
}
# Named and not brought: the page leaves its place out while the file is not there (meeting.rs, how_it_works_video).
NOT_MADE = {"/usr/share/nizho/meeting-mode/how-it-works.webm"}


class Programs(unittest.TestCase):
    def test_every_program_is_ours_and_installed_or_known(self):
        found = programs(ALL)
        self.assertGreater(len(found), 20, "the reading still understands the code")
        for name in sorted(found):
            with self.subTest(program=name):
                if name.startswith("/") or name.startswith("nizho-"):
                    path = name if name.startswith("/") else f"/usr/bin/{name}"
                    if path == "/usr/bin/kdeconnectd":
                        self.assertIn("test -f /etc/xdg/autostart/org.kde.kdeconnect.daemon.desktop", CONTAINERFILE)
                    else:
                        self.assertIsNotNone(installed(path), f"nothing in the Containerfile brings {path}")
                else:
                    self.assertIn(name, FOREIGN_PROGRAMS, "a new program: who brings it?")
        self.assertIn("@kde-desktop-environment", CONTAINERFILE)
        self.assertRegex(CONTAINERFILE, r"(?m)^COPY --from=vara-builder \S+ /usr/bin/vara$")

    def test_every_program_any_of_our_programs_starts_is_in_the_image(self):
        # "nizho-settings" stood here twice while the image has it as nizho-settings-gtk: two buttons that did nothing.
        code = {str(p.relative_to(ROOT)): without_tests(p.read_text()) for p in sorted(SHELL.glob("*/src/**/*.rs")) if p.stem != "tests"}
        started = {(f, n) for f, text in code.items() for n in programs(text) | set(re.findall(r'"(/usr/(?:bin|libexec)/nizho-[\w-]+)"', text))}
        entries = [p for d in ("desktop", "system", "convert", "apps") for end in ("*.desktop", "*.service") for p in (ROOT / d).rglob(end)]
        started |= {(str(p.relative_to(ROOT)), n) for p in entries
                    for n in re.findall(r"(?m)^(?:Try)?Exec(?:Start(?:Pre|Post)?|Stop|Reload)?=[-!+@:]*((?:/usr/(?:bin|libexec)/)?nizho-[\w-]+)", p.read_text())}
        self.assertGreater(len(started), 100, "the reading still understands the code")
        for file, name in sorted(started):
            with self.subTest(file=file, program=name):
                path = name if name.startswith("/") else f"/usr/bin/{name}"
                if "nizho-" in name:
                    made = re.search(r"(?m)(?:^COPY --from=\S+ \S+ |/out(?:/[\w-]+)?)" + re.escape(path) + r"(?=['\s])", CONTAINERFILE)
                    self.assertTrue(installed(path) or made or path in ONLY_ON_REQUEST, f"nothing in the Containerfile brings {path}")
                elif not name.startswith("/") and re.fullmatch(r"[a-z][\w-]+", name) and file != "nizho-shell/nizho-install-ui/src/backend.rs":
                    self.assertIn(name, {**FOREIGN_PROGRAMS, **FOREIGN_ELSEWHERE}, "a new program: who brings it?")

    def test_every_path_of_a_program_of_ours_is_installed(self):
        for path in sorted(set(re.findall(r'"(/usr/(?:bin|libexec)/nizho-[\w-]+)"', ALL))):
            with self.subTest(path=path):
                self.assertIsNotNone(installed(path), f"nothing in the Containerfile brings {path}")

    def test_every_word_is_one_the_helper_knows(self):
        for helper, words in WORDS.items():
            text = re.sub(r"(?m)^\s*#.*$", "", read(helper))
            for file, piece in words:
                with self.subTest(helper=helper, word=piece):
                    self.assertIn(piece, CODE[f"nizho-settings/src/{file}"], "Settings no longer says this")
                    word = re.escape(piece.strip('"'))
                    self.assertRegex(text, rf"""(?m)["']{word}["']|(?:^|[\s|(:]){word}(?:\||\)|:)|= {word}\b""", "the helper does not know this word")

    def test_every_helper_that_runs_as_root_has_its_own_action(self):
        policies = "\n".join(p.read_text() for p in ROOT.glob("system/polkit/*.policy"))
        copied = "\n".join(re.findall(r"(?m)^COPY .*polkit.*$", CONTAINERFILE))
        for helper in ("nizho-remote-login", "nizho-home-network", "nizho-phone-link", "nizho-sign-in"):
            with self.subTest(helper=helper):
                self.assertIn(f'"/usr/libexec/{helper}"', ALL)
                action = re.search(rf'<annotate key="org.freedesktop.policykit.exec.path">/usr/libexec/{helper}</annotate>', policies)
                self.assertIsNotNone(action, "pkexec would ask with its general words, or refuse")
                self.assertIn(f"org.nizho.{helper.removeprefix('nizho-')}.policy", copied + CONTAINERFILE)

    def test_every_unit_is_there(self):
        for unit in sorted(set(re.findall(r'"([a-z][\w-]*\.(?:service|timer|socket))"', ALL))):
            with self.subTest(unit=unit):
                if unit == "nizho-remote-login-off.timer":  # made while it runs
                    self.assertIn("TIMER=nizho-remote-login-off\n", read("system/nizho-remote-login"))
                    continue
                self.assertTrue((ROOT / "system/systemd" / unit).is_file())
                self.assertRegex(CONTAINERFILE, rf"system/systemd/{re.escape(unit)} (?:\S+ )*/usr/lib/systemd/(?:user|system)/")

    def test_every_page_of_plasma_is_a_known_one(self):
        found = set(re.findall(r'"(kcm_\w+)"', ALL))
        self.assertGreater(len(found), 10)
        self.assertEqual(found - MODULES, set(), "a new page: look it up in Plasma first")


class Bus(unittest.TestCase):
    def test_the_reading_understands_every_service(self):
        for name, (path, members) in SERVICES.items():
            with self.subTest(service=name):
                self.assertTrue(members)
                self.assertIn(f'"{path}"', read(SERVED[name]), "served under another path")
        self.assertEqual(SERVICES["org.nizho.nizhod"][1]["KeepOpen"], ("method", 1))
        self.assertEqual(SERVICES["org.nizho.nizhod"][1]["Forget"], ("method", 2))
        self.assertEqual(SERVICES["org.nizho.Priority"][1]["ScreenSaverMinutes"], ("write", 0))

    def test_the_shared_description_of_our_services_is_true(self):
        text = CODE["nizho-dashboard/src/dbus.rs"]
        for interface in ("org.nizho.nizhod", "org.nizho.pulse"):
            path, members = SERVICES[interface]
            trait = text.split(f'interface = "{interface}"', 1)[1]
            self.assertIn(f'default_path = "{path}"', trait.split("trait", 1)[0])
            body = trait.split(" {\n", 1)[1].split("\n}\n", 1)[0]
            called = re.findall(r"((?:    #\[[^\n]*\]\n)+)    fn (\w+)\(([^)]*)\)", body)
            self.assertGreater(len(called), 5)
            for flags, name, args in called:
                with self.subTest(interface=interface, member=name):
                    self.assertIn(pascal(name), members, "the service has no member of that name")
                    kind, count = members[pascal(name)]
                    self.assertEqual("property" in flags, kind != "method")
                    if kind == "method":
                        self.assertEqual(arguments(args), count, "another number of arguments")

    def test_the_calls_written_out_by_name_reach_a_member(self):
        for file, interface, member, kind, count in (
            ("main.rs", "org.nizho.Priority", "BatterySaver", "write", 0), ("main.rs", "org.nizho.Priority", "Active", "read", 0),
            ("main.rs", "org.nizho.Priority", "BatterySaverNote", "read", 0),
            ("screen_rate.rs", "org.nizho.Priority", "ScreenRate", "method", 0), ("screen_rate.rs", "org.nizho.Priority", "SetScreenRate", "method", 1),
            ("screen_saver.rs", "org.nizho.Priority", "ScreenSaver", "write", 0), ("screen_saver.rs", "org.nizho.Priority", "ScreenSaverMinutes", "write", 0),
            ("meeting.rs", "org.nizho.Meeting1", "DoNotDisturb", "read", 0), ("meeting.rs", "org.nizho.Meeting1", "ScreenHold", "read", 0),
            ("meeting.rs", "org.nizho.Meeting1", "PowerHold", "read", 0),
            ("bar.rs", "org.nizho.Crest", "TakesPush", "read", 0), ("bar.rs", "org.nizho.PrivacyIndicator", "Bars", "read", 0),
        ):
            with self.subTest(member=member):
                self.assertIn(f'"{member}"', CODE[f"nizho-settings/src/{file}"])
                self.assertIn(f'"{SERVICES[interface][0]}"', CODE[f"nizho-settings/src/{file}"])
                self.assertEqual(SERVICES[interface][1].get(member), (kind, count))

    def test_every_name_of_ours_has_a_service(self):
        names = set(re.findall(r'"(org\.nizho\.\w+)"', ALL))
        self.assertGreater(len(names), 6)
        self.assertEqual(names - set(SERVICES) - OWN_IDS, set())

    def test_every_name_of_others_is_a_known_one(self):
        self.assertEqual(set(re.findall(r'"(org\.(?:kde|freedesktop|fcitx)\.(?!DBus\.Error\.)[\w.]+)"', ALL)) - FOREIGN_BUS, set(), "a new name: look it up first")

    def test_the_desktop_scripts_call_what_is_there(self):
        calls = 0
        for file, text in SCRIPTS.items():
            for m in re.finditer(r'iface: *"(org\.nizho\.\w+)"', text):
                with self.subTest(file=file, interface=m[1]):
                    self.assertIn(m[1], SERVICES)
                    path, members = SERVICES[m[1]]
                    around = text[max(0, m.start() - 160):m.end() + 400]
                    self.assertIn(f'"{path}"', around)
                    member = re.match(r',\s*member: *"(\w+)", *arguments: *(\[.*?\]), *signature: *"\((\w*)\)"', text[m.end():], re.S)
                    if member:
                        calls += 1
                        self.assertEqual(members.get(member[1]), ("method", len(member[3])))
            for m in re.finditer(r'callDBus\("(org\.nizho\.\w+)", "([^"]+)", "[^"]+", "(\w+)"((?:, [\w.]+)*)\)', text):
                calls += 1
                with self.subTest(file=file, member=m[3]):
                    path, members = SERVICES[m[1]]
                    self.assertEqual((m[2], members.get(m[3])), (path, ("method", m[4].count(","))))
        self.assertGreater(calls, 2, "the reading still understands the scripts")

    def test_the_hotspot_menu_asks_for_what_the_service_has(self):
        text = SCRIPTS["desktop/plasma-quicksettings/contents/ui/backend/Hotspot.qml"]
        asked = re.findall(r'\bask\("(\w+)", *\[(.*?)\], *"\((\w*)\)"', text)
        for member, _, signature in asked:
            with self.subTest(member=member):
                self.assertEqual(SERVICES["org.nizho.Hotspot1"][1].get(member), ("method", len(signature)))


class Places(unittest.TestCase):
    def test_every_file_of_ours_is_made_or_installed_somewhere(self):
        others = CONTAINERFILE + "\n".join(
            p.read_text(errors="ignore") for d in ("system", "nizhod/src", "desktop/plasma-updates", "nizho-shell/nizho-meeting/src", "scripts")
            for p in sorted((ROOT / d).rglob("*")) if p.is_file() and p.stat().st_size < 400_000 and p.name != Path(__file__).name)
        self.assertRegex(CODE["nizho-settings/src/meeting.rs"], r"if !Path::new\(VIDEO\)\.is_file\(\) \{\n\s*return None;")
        for path in sorted(set(re.findall(r'"((?:/etc|/run|/var|/usr/share|/usr/lib)/[^"{}\\]*[Nn]izho[^"{}\\]*)"', ALL)) - NOT_MADE):
            with self.subTest(path=path):
                known = path in others or path.rsplit("/", 1)[0] in others and path.rsplit("/", 1)[1] in others
                if not known and path.startswith("/usr/share/wallpapers/"):
                    known = path.split("/")[4].rstrip("-") in others
                self.assertTrue(known, "nothing else in this tree names this file")

    def test_every_link_leads_to_a_page(self):
        pages = set(re.findall(r'Page \{ name: "([^"]+)"', CODE["nizho-settings/src/main.rs"]))
        self.assertGreater(len(pages), 12)
        resolve = CODE["nizho-settings/src/address.rs"]
        privacy = set(re.findall(r'"(\w+)"', resolve.split("const PRIVACY", 1)[1].split(";\n", 1)[0].split("= [", 1)[1])) | {"apps"}
        parts = {"Devices/phone", "Devices/touchpad", "Wi-Fi/share", "General/health", "Overview/health"} | {f"Privacy/{p}" for p in privacy}
        for part in ("phone", "touchpad", "share", "health"):
            self.assertIn(f'"{part}"', resolve)
        addresses = set(re.findall(r'parts::link\([^\n]*, "([^"]*)"\),?\n', ALL)) | set(re.findall(r'"((?:[A-Z][\w-]+)/[a-z]+)"', ALL))
        for file in ("quicksettings", "statuspill", "dot-privacy"):
            for text in (t for f, t in SCRIPTS.items() if f"plasma-{file}/" in f):
                addresses |= set(re.findall(r"nizho-settings-gtk --page[= ]'?\"?([A-Z][\w /-]*\w)", text))
        self.assertGreater(len(addresses), 8)
        for address in sorted(addresses):
            with self.subTest(address=address):
                self.assertTrue(address in pages or address in parts, "no page of that name")


class Hangs(unittest.TestCase):
    def test_the_look_helper_is_never_waited_for_without_an_end(self):
        self.assertEqual(ALL.count('"/usr/libexec/nizho-apply-look"'), ALL.count('Command::new("timeout").args(["60", "/usr/libexec/nizho-apply-look"])'))

    def test_a_row_opens_one_page_and_not_the_whole_of_system_settings(self):
        for name, code in CODE.items():
            with self.subTest(file=name):
                self.assertNotRegex(code, r'\[\s*"systemsettings",\s*(?:"kcm|module)', "open_page opens the single page")
        self.assertEqual(ALL.count('"kcmshell6"'), 2, "open_page, and the network page with its network")

    def test_a_row_that_opens_another_window_has_the_sign_for_it(self):
        code, rows = CODE["nizho-settings/src/main.rs"], 0
        for m in re.finditer(r"(\w+)\.connect_activated\([^;]*?\b(?:open_app|open_page|run_in_terminal)\(", code):
            body = code[code.rindex("\nfn ", 0, m.start()):code.index("\n}\n", m.start())]
            with self.subTest(row=m[0][:60]):
                rows += 1
                self.assertNotIn(m[1] + ".add_suffix(&parts::chevron())", body, "the arrow of a page of Settings")
        self.assertGreater(rows, 5, "the reading finds the rows")

    def test_only_this_accounts_programs_are_counted_and_stopped(self):
        for m in re.finditer(r'(?:run_ok\(|Command::new\()"p(?:grep|kill)"[^;]*', ALL):
            self.assertIn('"-u"', m[0], "another account's program would count as this one's")

    def test_no_row_opens_a_program_in_silence(self):
        self.assertNotRegex(CODE["nizho-settings/src/main.rs"], r"let _ = Command::new\([^;]*\.spawn\(\)", "open_app says when it did not start")
        for name, code in CODE.items():
            with self.subTest(file=name):
                if name.startswith("nizho-settings/"):
                    self.assertNotRegex(code, r'Command::new\("(systemsettings|konsole)"\)', "open_app says when it did not start")


class Runs(unittest.TestCase):
    def test_what_settings_writes_for_crest_is_what_crest_reads(self):
        """One file for its settings and one for the folders, with the same keys, limit and kinds of network drive."""
        crest = read("desktop/nizho-crest/main.cpp")
        for key in ("HomeClipboard", "Rest"):
            self.assertIn(f'value(QStringLiteral("{key}"))', crest)
            self.assertIn(f'"{key}"', CODE["nizho-settings/src/bar.rs"])
        self.assertRegex(read("desktop/nizho-crest/CMakeLists.txt"), r"CREST_CONFIG\W+(nizhocrestrc|\$\{CREST_BRAND\}crestrc)")
        self.assertIn('"nizhocrestrc"', CODE["nizho-settings/src/bar.rs"])
        rows, projects = CODE["nizho-settings/src/projects.rs"], read("desktop/nizho-crest/data/projects.cpp") + read("desktop/nizho-crest/data/projects.h")
        self.assertIn('"nizho-crest/projects"', rows)
        self.assertIn('"/" CREST_APP "/projects"', projects)
        most = re.search(r"\bMOST = (\d+)", projects)
        self.assertEqual(most.group(1), re.search(r"\bMOST: usize = (\d+)", rows).group(1))
        self.assertIn(f"up to {most.group(1)} folders", rows)
        kinds = [set(re.findall(r'"(\w+)"', re.search(start + r"(.*?)[\]}];", text, re.S).group(1)))
                 for start, text in ((r"network\[\] = \{", read("desktop/nizho-crest/media.cpp")), (r"NETWORK: \[&str; \d+\] = \[", rows))]
        self.assertEqual(*kinds)

    def test_a_change_to_the_desktop_files_alone_runs_this_test(self):
        workflow = (ROOT / ".github/workflows/checks.yml").read_text()
        self.assertEqual(workflow.count('      - "desktop/**"\n'), 2, "for a push and for a pull request")

    def test_the_words_light_and_dark_mode_lead_to_settings(self):
        """The launcher asks Plasma, which finds an app only when each typed word is in its name or keywords."""
        for name in ("org.nizho.settings", "nizho-settings"):
            entry = (ROOT / f"desktop/desktop-files/{name}.desktop").read_text()
            words = entry.split("Keywords=")[1].splitlines()[0].split(";")
            for word in ("light", "dark", "mode", "theme"):
                self.assertIn(word, words)


class Reading(unittest.TestCase):
    def test_a_name_without_another_side_is_found(self):
        self.assertIsNone(installed("/usr/libexec/nizho-no-such-helper"))
        self.assertIsNotNone(installed("/usr/bin/nizho-dock-switch"))
        self.assertEqual(programs('Command::new("timeout").args(["30", "/usr/libexec/x"]); open_app(&row, "A", &["b"]);'), {"timeout", "/usr/libexec/x", "b"})
        sample = '#[interface(name = "a.b")]\nimpl X {\n    /// c\n    #[zbus(property)]\n    async fn is_on(&self) -> bool {\n    }\n' \
                 '    async fn do_it(\n        &self,\n        a: &str, b: Vec<(u8, u8)>,\n        #[zbus(header)] h: H<\'_>,\n    ) -> R<()> {\n    }\n}\n'
        self.assertEqual(rust_members(sample, "a.b"), {"IsOn": ("read", 0), "DoIt": ("method", 2)})


if __name__ == "__main__":
    unittest.main()
