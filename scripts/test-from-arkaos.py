"""nizho-from-arkaos in fake roots: nothing is lost, nothing is overwritten, and every kill point recovers.

    python3 -I scripts/test-from-arkaos.py

Never touches the real system: NIZHO_ROOT points at a temporary folder, the
account and firewall commands are stand-ins on PATH, and the per-user part
runs directly (no setpriv), so the privilege drop is NOT exercised here.
"""
import hashlib
import json
import os
import re
from pathlib import Path
import shlex
import shutil
import stat
import subprocess
import sys
import tempfile
import unittest

# The first lines of a stand-in: sh starts Python, so a Python in a folder with a space in its name works too. With the
# usual #! line such a stand-in does not start, and the real useradd is run instead.
PYTHON = """#!/bin/sh
'''exec' %s "$0" "$@"
' '''
""" % shlex.quote(sys.executable)

ROOT = Path(__file__).resolve().parent.parent
SCRIPT = ROOT / "system" / "nizho-from-arkaos"
NOW = "2026-12-20T10:00:00+0530"

STUBS = {
    "useradd": r'''
import os, sys
root = os.environ["NIZHO_ROOT"]
name = sys.argv[-1]
open(root + "/etc/passwd", "a").write("%s:x:977:977::/home/%s:/bin/bash\n" % (name, name))
open(root + "/etc/group", "a").write("%s:x:977:\n" % name)
open(root + "/etc/shadow", "a").write("%s:!:20000:0:99999:7:::\n" % name)
os.makedirs(root + "/var/home/" + name, exist_ok=True)
open(root + "/calls.log", "a").write("useradd " + " ".join(sys.argv[1:]) + "\n")
''',
    "passwd": r'''
import os, sys
root = os.environ["NIZHO_ROOT"]
assert sys.argv[1] == "-l"
name = sys.argv[2]
path = root + "/etc/shadow"
mode = os.stat(path).st_mode
lines = open(path).read().splitlines()
out = []
for line in lines:
    f = line.split(":")
    if f[0] == name and not f[1].startswith("!"):
        f[1] = "!" + f[1]
    out.append(":".join(f))
open(path, "w").write("\n".join(out) + "\n")
os.chmod(path, mode)
open(root + "/calls.log", "a").write("passwd -l " + name + "\n")
''',
    "usermod": r'''
import os, sys
root = os.environ["NIZHO_ROOT"]
assert sys.argv[1] == "--expiredate"
days, name = sys.argv[2], sys.argv[3]
path = root + "/etc/shadow"
mode = os.stat(path).st_mode
out = []
for line in open(path).read().splitlines():
    f = line.split(":")
    if f[0] == name:
        f[7] = days
    out.append(":".join(f))
open(path, "w").write("\n".join(out) + "\n")
os.chmod(path, mode)
open(root + "/calls.log", "a").write("usermod --expiredate %s %s\n" % (days, name))
''',
    "systemd-sysusers": r'''
import os
open(os.environ["NIZHO_ROOT"] + "/calls.log", "a").write("systemd-sysusers\n")
''',
    "firewall-offline-cmd": r'''
import os, sys
root = os.environ["NIZHO_ROOT"]
zone = root + "/etc/firewalld/zones/nizho.xml"
kind, _, value = sys.argv[2].partition("=")
want = '<%s name="%s"/>' % ("service", value) if "service" in kind else '<port spec="%s"/>' % value
have = open(zone).read() if os.path.exists(zone) else ""
if kind.startswith("--query"):
    sys.exit(0 if want in have else 1)
os.makedirs(os.path.dirname(zone), exist_ok=True)
open(zone, "a").write(want + "\n")
open(root + "/calls.log", "a").write("firewall-offline-cmd " + " ".join(sys.argv[1:]) + "\n")
''',
}

ARKAD_TOML = '''check_interval_secs = 30

[dns]
server = "1.1.1.1"
tls_name = "one.one.one.one"

[hostname]
name = "mypc"
'''
NIZHOD_TOML = '''check_interval_secs = 60

[dns]
server = "9.9.9.9"
tls_name = "dns.quad9.net"

[hostname]
name = "nizho"

[phone_link]
state_path = "/etc/nizho/phone-link"
'''
DEFAULT_ZONE = '<zone><short>ArkaOS</short><service name="dhcpv6-client"/></zone>\n'
USER_ZONE = ('<zone><short>ArkaOS</short><service name="dhcpv6-client"/><service name="ssh"/>'
             '<service name="mdns"/><port port="8080" protocol="tcp"/><forward-port port="80" protocol="tcp" to-port="8080"/></zone>\n')


def put(root, rel, content, mode=0o644):
    path = Path(root) / rel.lstrip("/")
    path.parent.mkdir(parents=True, exist_ok=True)
    if isinstance(content, str):
        content = content.encode()
    path.write_bytes(content)
    path.chmod(mode)
    return path


def build_root(tmp, arkad=ARKAD_TOML, user_zone=USER_ZONE, with_stamp=True, hostname=None):
    root = Path(tmp) / "root"
    root.mkdir()
    put(root, "/etc/passwd", "root:x:0:0:root:/root:/bin/bash\narkasetup:x:1000:1000::/home/arkasetup:/bin/bash\ntester:x:1001:1001:Tester:/home/tester:/bin/bash\n")
    put(root, "/etc/group", "root:x:0:\narkasetup:x:1000:\ntester:x:1001:\nwheel:x:10:tester\n")
    put(root, "/etc/shadow", "root:!::0:99999:7:::\narkasetup:!!:20000:0:99999:7:::\ntester:$6$salt$hashhash:20100:0:99999:7:::\n", 0o640)
    put(root, "/etc/gshadow", "root:::\narkasetup:!::\ntester:!::\n", 0o640)
    put(root, "/etc/subuid", "tester:100000:65536\n")
    put(root, "/etc/subgid", "tester:100000:65536\n")
    # the image's own users, one of them missing from /etc
    put(root, "/usr/etc/passwd", "root:x:0:0:root:/root:/bin/bash\nsysfoo:x:990:990:foo:/:/usr/sbin/nologin\nclash:x:1001:1001:x:/:/sbin/nologin\n")
    put(root, "/usr/etc/group", "root:x:0:\nsysfoo:x:990:\n")
    put(root, "/usr/etc/shadow", "sysfoo:!!:19000:::::\n", 0o640)
    if arkad is not None:
        put(root, "/etc/arkad/arkad.toml", arkad)
    if hostname is not None:
        put(root, "/etc/hostname", hostname)
    put(root, "/etc/systemd/resolved.conf.d/99-arkad-dot.conf", "[Resolve]\nDNSOverTLS=yes\n")
    put(root, "/etc/sysctl.d/99-arkad-ipv6-privacy.conf", "net.ipv6.conf.all.use_tempaddr=2\n")
    put(root, "/etc/NetworkManager/conf.d/00-arkaos-mac-random.conf", "[connection]\nwifi.cloned-mac-address=stable-ssid\n")
    put(root, "/etc/NetworkManager/conf.d/90-arkaos-connectivity-check.conf", "[connectivity]\nenabled=false\n")
    put(root, "/etc/NetworkManager/system-connections/home.nmconnection", "[connection]\nid=home\n[wifi-security]\npsk=secret\n", 0o600)
    put(root, "/etc/sudoers.d/95-arkaos-oobe", "arkasetup ALL=(root) NOPASSWD: /usr/libexec/arkaos-oobe-apply\n", 0o440)
    put(root, "/etc/sudoers.d/95-nizho-oobe", "nizhosetup ALL=(root) NOPASSWD: /usr/libexec/nizho-oobe-apply\n", 0o440)
    put(root, "/etc/sudoers.d/99-arkaos-settings", "%wheel ALL=(root) NOPASSWD: /usr/libexec/arka-network-settings\n", 0o440)
    put(root, "/etc/sddm.conf.d/kde_settings.conf", "[Theme]\nCurrent=arkaos\n[Users]\nMaximumUid=60000\n")
    put(root, "/etc/firewalld/firewalld.conf", "DefaultZone=arkaos\nLogDenied=off\n")
    if user_zone is not None:
        put(root, "/etc/firewalld/zones/arkaos.xml", user_zone)
    put(root, "/usr/share/nizho/from-arkaos/arkaos-zone-default.xml", DEFAULT_ZONE)
    put(root, "/etc/nizhod/nizhod.toml", NIZHOD_TOML)
    put(root, "/etc/nizho/existing-nizho-file", "nizho's own\n")
    if with_stamp:
        put(root, "/var/lib/arkaos-firstboot-done", "")
    home = root / "var/home/tester"
    put(home, "Documents/notes.txt", "my notes\n")
    put(home, "Pictures/photo.jpg", bytes(range(256)) * 40)
    put(home, ".ssh/id_ed25519", "PRIVATE KEY\n", 0o600)
    put(home, ".ssh/known_hosts", "host key\n")
    put(home, ".local/share/keyrings/login.keyring", bytes(range(200)), 0o600)
    put(home, ".local/share/kwalletd/kdewallet.kwl", bytes(range(100, 250)), 0o600)
    put(home, ".var/app/org.example.App/data/save.db", "flatpak data\n")
    put(home, ".local/share/containers/storage/overlay/layer", "podman layer\n")
    ff = ".local/share/arka-firefox/firefox"
    put(home, ff + "/profiles.ini", "[Profile0]\nName=default\nPath=abcd.default\nDefault=1\n")
    put(home, ff + "/abcd.default/places.sqlite", bytes(range(256)) * 20)
    put(home, ff + "/abcd.default/key4.db", bytes(range(255, 0, -1)) * 5)
    put(home, ff + "/abcd.default/logins.json", '{"logins":[{"id":1}]}\n')
    put(home, ff + "/abcd.default/extensions/ext.xpi", bytes(range(50)))
    (home / ".local/share/arka-firefox").chmod(0o700)
    put(home, ".config/arka-look", "dark\n")
    put(home, ".config/arkaos/wallpaper", "/var/home/tester/Pictures/photo.jpg\n")
    put(home, ".config/arkaoswallpaperrc", "[General]\nx=1\n")
    put(home, ".config/arka-showdesktop-keys", "keys\n")
    put(home, ".config/arka-spaces-done", "done-arka\n")
    put(home, ".config/nizho-spaces-done", "done-nizho\n")  # already a Nizho file: must survive
    put(home, ".config/arka-accent", "blue\n")
    stubs = Path(tmp) / "bin"
    stubs.mkdir()
    for name, body in STUBS.items():
        put(stubs, name, PYTHON + body, 0o755)
    return root, stubs


def env_for(root, stubs, **extra):
    env = {"PATH": "%s:/usr/bin:/bin" % stubs, "NIZHO_ROOT": str(root), "NIZHO_FROM_ARKAOS_NOW": NOW,
           "NIZHO_FROM_ARKAOS_RUNAS": ""}
    env.update(extra)
    return env


def run_one(root, stubs, *args, **extra):
    return subprocess.run([sys.executable, "-I", str(SCRIPT), *args], env=env_for(root, stubs, **extra), capture_output=True, text=True)


def run_script(root, stubs, *args, **extra):
    """With no arguments: one boot, the system unit then the user-files unit (as systemd orders them)."""
    if args:
        return run_one(root, stubs, *args, **extra)
    first = run_one(root, stubs, **extra)
    if first.returncode not in (0, 75):
        return first
    second = run_one(root, stubs, "--user-files", **extra)
    combined = subprocess.CompletedProcess(second.args, first.returncode or second.returncode,
                                           first.stdout + second.stdout, first.stderr + second.stderr)
    return combined


def sha(path):
    return hashlib.sha256(Path(path).read_bytes()).hexdigest()


def snapshot(root, skip=("var/log", "calls.log")):
    """relative path -> (kind, sha256, mode, uid, gid) of everything under root."""
    out = {}
    root = Path(root)
    for path in sorted(root.rglob("*")):
        rel = str(path.relative_to(root))
        if any(rel == s or rel.startswith(s + "/") for s in skip):
            continue
        st = path.lstat()
        if path.is_symlink():
            out[rel] = ("link", os.readlink(path), 0, st.st_uid, st.st_gid)
        elif path.is_file():
            out[rel] = ("file", sha(path), stat.S_IMODE(st.st_mode), st.st_uid, st.st_gid)
        else:
            out[rel] = ("dir", "", stat.S_IMODE(st.st_mode), st.st_uid, st.st_gid)
    return out


MOVED = ["etc/systemd/resolved.conf.d/99-arkad-dot.conf", "etc/sysctl.d/99-arkad-ipv6-privacy.conf",
         "etc/NetworkManager/conf.d/00-arkaos-mac-random.conf", "etc/sudoers.d/95-arkaos-oobe", "etc/sudoers.d/99-arkaos-settings",
         "etc/sudoers.d/95-nizho-oobe"]
EDITED = ["etc/passwd", "etc/group", "etc/shadow", "etc/gshadow", "etc/sddm.conf.d/kde_settings.conf",
          "etc/nizhod/nizhod.toml", "etc/firewalld/firewalld.conf"]


def new_switch_from_arkaos(root, dns="[Resolve]\nDNSOverTLS=opportunistic\n"):
    """The user went back to ArkaOS and switched again: this deployment's /etc is a fresh merge from ArkaOS's
    (no Nizho markers, ArkaOS's privacy files and setup sudo rules back); /var is kept as it was."""
    shutil.rmtree(root / "etc/nizho/from-arkaos", ignore_errors=True)
    put(root, "/etc/systemd/resolved.conf.d/99-arkad-dot.conf", dns)
    put(root, "/etc/sudoers.d/95-nizho-oobe", "nizhosetup ALL=(root) NOPASSWD: /usr/libexec/nizho-oobe-apply\n", 0o440)
    put(root, "/etc/sudoers.d/95-arkaos-oobe", "arkasetup ALL=(root) NOPASSWD: /usr/libexec/arkaos-oobe-apply\n", 0o440)


class FromArkaosTest(unittest.TestCase):
    def fresh(self, **kw):
        tmp = tempfile.TemporaryDirectory(prefix="nizho-from-arkaos-test-")
        self.addCleanup(tmp.cleanup)
        root, stubs = build_root(tmp.name, **kw)
        return root, stubs, tmp.name

    def clean_run(self, **kw):
        root, stubs, tmp = self.fresh(**kw)
        proc = run_script(root, stubs)
        self.assertEqual(proc.returncode, 0, proc.stdout + proc.stderr)
        return root, stubs, tmp

    # 1, 2, 3
    def test_nothing_is_lost_and_nothing_overwritten(self):
        root, stubs, tmp = self.fresh()
        before = snapshot(root)
        proc = run_script(root, stubs)
        self.assertEqual(proc.returncode, 0, proc.stdout + proc.stderr)
        after = snapshot(root)
        frm = "var/lib/nizho/from-arkaos"
        manifest = json.loads((root / frm / "manifest.json").read_text())
        moved = {e["path"].lstrip("/"): e for e in manifest["entries"] if e["action"] == "moved"}
        edited = {e["path"].lstrip("/") for e in manifest["entries"] if e["action"] in ("edited", "appended")}
        self.assertEqual(sorted(moved), sorted(MOVED))
        self.assertTrue(set(EDITED) <= edited, edited)
        for rel, old in before.items():
            if rel in moved:
                self.assertNotIn(rel, after, rel)
                backup = root / frm / moved[rel]["backup"]
                self.assertEqual(sha(backup), old[1], rel)
                self.assertEqual(moved[rel]["sha256"], old[1])
                self.assertEqual(int(moved[rel]["mode"], 8), old[2])
                self.assertEqual(stat.S_IMODE(backup.stat().st_mode), old[2])
            elif rel in EDITED:
                backup = root / frm / "etc" / rel[len("etc/"):]
                self.assertEqual(sha(backup), old[1], "original of %s kept" % rel)
                self.assertEqual(after[rel][2:], old[2:], "mode and owner of %s kept" % rel)
            elif old[0] == "dir":
                self.assertIn(rel, after, rel)
            else:
                self.assertEqual(after[rel], old, "changed: " + rel)
        # personal files, keyrings, keys, Wi-Fi, flatpak data, podman data: unchanged (covered above) and present
        for rel in ("var/home/tester/Documents/notes.txt", "var/home/tester/.ssh/id_ed25519", "var/home/tester/.local/share/keyrings/login.keyring",
                    "var/home/tester/.local/share/kwalletd/kdewallet.kwl", "var/home/tester/.var/app/org.example.App/data/save.db",
                    "var/home/tester/.local/share/containers/storage/overlay/layer", "etc/NetworkManager/system-connections/home.nmconnection",
                    "var/home/tester/.local/share/arka-firefox/firefox/abcd.default/key4.db", "etc/arkad/arkad.toml",
                    "etc/NetworkManager/conf.d/90-arkaos-connectivity-check.conf", "etc/firewalld/zones/arkaos.xml",
                    "etc/nizho/existing-nizho-file"):
            self.assertEqual(after[rel], before[rel], rel)
        # new files are only the expected ones
        new = sorted(set(after) - set(before))
        for rel in new:
            self.assertTrue(rel.startswith(frm) or rel.startswith("etc/nizho/from-arkaos") or rel in (
                "var/lib/nizho-firstboot-done", "var/lib/nizho", "etc/sddm.conf.d/32-nizho-hide-arkasetup.conf", "etc/nizho",
                "var/home/tester/.local/share/nizho", "var/home/tester/.local/share/nizho/firefox-profile",
                "var/home/nizhosetup", "var/home/tester/.config/nizho-look", "var/home/tester/.config/nizho",
                "var/home/tester/.config/nizho/wallpaper", "var/home/tester/.config/nizhowallpaperrc",
                "var/home/tester/.config/nizho-showdesktop-keys") or rel.startswith("var/home/tester/.local/share/nizho/firefox-profile/"), rel)
        self.assertEqual(sorted(p for p in after if p.endswith(".partial") or p.endswith(".nfa-tmp")), [])

    # 3 specifically
    def test_existing_nizho_file_not_overwritten(self):
        root, stubs, _ = self.clean_run()
        self.assertEqual((root / "var/home/tester/.config/nizho-spaces-done").read_text(), "done-nizho\n")
        self.assertEqual((root / "etc/nizho/existing-nizho-file").read_text(), "nizho's own\n")
        self.assertEqual((root / "var/home/tester/.config/nizho-look").read_text(), "dark\n")
        self.assertEqual((root / "var/home/tester/.config/arka-look").read_text(), "dark\n")

    # 4
    def test_firefox_copy_equals_source(self):
        root, stubs, _ = self.clean_run()
        src = root / "var/home/tester/.local/share/arka-firefox"
        dst = root / "var/home/tester/.local/share/nizho/firefox-profile"
        for f in src.rglob("*"):
            if f.is_file():
                other = dst / f.relative_to(src)
                self.assertEqual(sha(f), sha(other), f)
        self.assertEqual(sorted(str(f.relative_to(src)) for f in src.rglob("*")), sorted(str(f.relative_to(dst)) for f in dst.rglob("*")))
        self.assertEqual(stat.S_IMODE(dst.stat().st_mode), 0o700)
        self.assertFalse((dst.parent / "firefox-profile.partial").exists())

    def test_firefox_existing_profile_kept_and_empty_folder_filled(self):
        root, stubs, _ = self.fresh()
        dst = root / "var/home/tester/.local/share/nizho/firefox-profile"
        put(dst, "mine.txt", "nizho profile\n")
        self.assertEqual(run_script(root, stubs).returncode, 0)
        self.assertEqual(sorted(f.name for f in dst.iterdir()), ["mine.txt"])
        root2, stubs2, _ = self.fresh()
        dst2 = root2 / "var/home/tester/.local/share/nizho/firefox-profile"
        dst2.mkdir(parents=True)
        self.assertEqual(run_script(root2, stubs2).returncode, 0)
        self.assertTrue((dst2 / "firefox/abcd.default/logins.json").is_file())

    def test_wallpaper_pointing_at_arkaos_default_not_copied(self):
        root, stubs, _ = self.fresh()
        put(root, "/var/home/tester/.config/arkaos/wallpaper", "/usr/share/arka/wallpapers/default-dark.png\n")
        self.assertEqual(run_script(root, stubs).returncode, 0)
        self.assertFalse((root / "var/home/tester/.config/nizho/wallpaper").exists())
        self.assertTrue((root / "var/home/tester/.config/nizhowallpaperrc").exists())

    # 5
    def test_nizhod_toml_mapping(self):
        root, stubs, _ = self.clean_run()
        text = (root / "etc/nizhod/nizhod.toml").read_text()
        import tomllib
        cfg = tomllib.loads(text)
        self.assertEqual(cfg["check_interval_secs"], 30)
        self.assertEqual(cfg["dns"], {"server": "1.1.1.1", "tls_name": "one.one.one.one"})
        self.assertEqual(cfg["hostname"]["name"], "mypc")
        self.assertEqual(cfg["phone_link"]["state_path"], "/etc/nizho/phone-link")
        self.assertEqual((root / "etc/firewalld/firewalld.conf").read_text(), "DefaultZone=nizho\nLogDenied=off\n")

    def test_default_hostname_arka_is_kept(self):
        root, stubs, _ = self.clean_run(arkad=ARKAD_TOML.replace("mypc", "arka"))
        import tomllib
        self.assertEqual(tomllib.loads((root / "etc/nizhod/nizhod.toml").read_text())["hostname"]["name"], "arka")

    def test_hostname_comes_from_etc_hostname_when_arkad_toml_has_none(self):
        import tomllib
        no_name = ARKAD_TOML.replace('[hostname]\nname = "mypc"\n', "")
        for arkad in (no_name, None):
            root, stubs, _ = self.clean_run(arkad=arkad, hostname="arka\n")
            self.assertEqual(tomllib.loads((root / "etc/nizhod/nizhod.toml").read_text())["hostname"]["name"], "arka")

    def test_arkad_toml_name_wins_over_etc_hostname(self):
        import tomllib
        root, stubs, _ = self.clean_run(hostname="arka\n")
        self.assertEqual(tomllib.loads((root / "etc/nizhod/nizhod.toml").read_text())["hostname"]["name"], "mypc")

    def test_a_bad_etc_hostname_is_not_carried(self):
        import tomllib
        for bad in ("My_PC\n", "", "a b\n"):
            root, stubs, _ = self.clean_run(arkad=None, hostname=bad)
            self.assertEqual(tomllib.loads((root / "etc/nizhod/nizhod.toml").read_text())["hostname"]["name"], "nizho")

    def test_bad_values_are_refused(self):
        bad = 'check_interval_secs = 5\n[dns]\nserver = "not-an-ip"\ntls_name = "bad name!"\n[hostname]\nname = "My_PC"\n'
        root, stubs, _ = self.fresh(arkad=bad)
        proc = run_script(root, stubs)
        self.assertEqual(proc.returncode, 0, proc.stdout + proc.stderr)
        self.assertEqual((root / "etc/nizhod/nizhod.toml").read_text(), NIZHOD_TOML)
        self.assertIn("not copied", proc.stdout)
        for bad_value in ('server = "1.1.1.1; rm -rf /"', 'name = "UPPER"', 'name = "-lead"', 'name = ""'):
            r2, s2, _ = self.fresh(arkad=ARKAD_TOML.replace('server = "1.1.1.1"', 'server = "9.9.9.9"').replace('name = "mypc"', "") + "\n" + bad_value + "\n")
            self.assertEqual(run_script(r2, s2).returncode, 0)
            import tomllib
            tomllib.loads((r2 / "etc/nizhod/nizhod.toml").read_text())

    def test_broken_arkad_toml_leaves_nizhod_toml(self):
        root, stubs, _ = self.fresh(arkad="this is [not toml\n")
        self.assertEqual(run_script(root, stubs).returncode, 0)
        self.assertEqual((root / "etc/nizhod/nizhod.toml").read_text(), NIZHOD_TOML)

    def test_firewall_openings_are_listed_not_carried(self):
        root, stubs, _ = self.clean_run()
        self.assertFalse((root / "etc/firewalld/zones/nizho.xml").exists())
        self.assertNotIn("--add-service", (root / "calls.log").read_text())
        self.assertNotIn("--add-port", (root / "calls.log").read_text())
        self.assertIn("DefaultZone=nizho", (root / "etc/firewalld/firewalld.conf").read_text())
        self.assertEqual((root / "etc/firewalld/zones/arkaos.xml").read_text(), USER_ZONE)
        manifest = json.loads((root / "var/lib/nizho/from-arkaos/manifest.json").read_text())
        listed = manifest["firewall_openings_not_carried"]
        self.assertEqual(listed["services"], ["mdns", "ssh"])
        self.assertEqual(listed["ports"], ["8080/tcp"])
        self.assertEqual(listed["other_kinds"], ["forward-port"])
        log = (root / "var/log/nizho/from-arkaos.log").read_text()
        self.assertIn("mdns is not carried over; Nizho's settings have no switch for it yet", log)
        self.assertIn("not carried over (the nizho zone stays closed): service ssh", log)
        self.assertIn("port 8080/tcp", log)
        self.assertNotIn("turn it on", log)

    # 6
    def test_second_run_changes_nothing(self):
        root, stubs, _ = self.clean_run()
        first = snapshot(root)
        calls = (root / "calls.log").read_text()
        log_before = (root / "var/log/nizho/from-arkaos.log").read_text()
        proc = run_script(root, stubs)
        self.assertEqual(proc.returncode, 0)
        self.assertEqual(snapshot(root), first)
        self.assertEqual((root / "calls.log").read_text(), calls)
        self.assertEqual((root / "var/log/nizho/from-arkaos.log").read_text(), log_before)

    def test_rerun_with_markers_removed_still_idempotent(self):
        root, stubs, _ = self.clean_run()
        first = snapshot(root)
        shutil.rmtree(root / "var/lib/nizho/from-arkaos/steps")
        shutil.rmtree(root / "etc/nizho/from-arkaos/steps")
        (root / "var/lib/nizho/from-arkaos/done").unlink()
        (root / "etc/nizho/from-arkaos/done").unlink()
        self.assertEqual(run_script(root, stubs).returncode, 0)
        self.assertEqual(snapshot(root), first)

    # 7
    def test_kill_points_end_like_a_clean_run(self):
        clean_root, _, _ = self.clean_run()
        expected = snapshot(clean_root)
        # paths differ per temp folder only by the root, which snapshot makes relative
        for hook in ("NIZHO_FROM_ARKAOS_DIE_AFTER", "NIZHO_FROM_ARKAOS_DIE_BEFORE_MARKER"):
            for step in range(1, 7):
                root, stubs, _ = self.fresh()
                proc = run_script(root, stubs, **{hook: str(step)})
                self.assertEqual(proc.returncode, 137, (hook, step, proc.stdout, proc.stderr))
                self.assertFalse((root / "var/lib/nizho/from-arkaos/done").exists() and (root / "etc/nizho/from-arkaos/done").exists(), (hook, step))
                proc = run_script(root, stubs)
                self.assertEqual(proc.returncode, 0, (hook, step, proc.stdout, proc.stderr))
                self.assertEqual(snapshot(root), expected, (hook, step))

    def test_kill_in_firefox_copy_leaves_no_partial_after_rerun(self):
        clean_root, _, _ = self.clean_run()
        expected = snapshot(clean_root)
        root, stubs, _ = self.fresh()
        proc = run_script(root, stubs, NIZHO_FROM_ARKAOS_DIE_IN_COPY="1")
        self.assertEqual(proc.returncode, 137, proc.stdout + proc.stderr)
        self.assertTrue((root / "var/home/tester/.local/share/nizho/firefox-profile.partial").exists())
        self.assertFalse((root / "var/home/tester/.local/share/nizho/firefox-profile").exists())
        self.assertEqual(run_script(root, stubs).returncode, 0)
        self.assertEqual(snapshot(root), expected)
        # the ArkaOS profile was never touched
        self.assertTrue((root / "var/home/tester/.local/share/arka-firefox/firefox/abcd.default/key4.db").exists())

    def test_step_marker_written_after_work(self):
        root, stubs, _ = self.fresh()
        run_script(root, stubs, NIZHO_FROM_ARKAOS_DIE_BEFORE_MARKER="3")
        self.assertEqual(sorted(f.name for f in (root / "var/lib/nizho/from-arkaos/steps").iterdir()), ["1.done"])
        self.assertEqual(sorted(f.name for f in (root / "etc/nizho/from-arkaos/steps").iterdir()), ["2.done"])
        self.assertFalse((root / "etc/systemd/resolved.conf.d/99-arkad-dot.conf").exists())  # work was done, marker was not

    # 8
    def test_setup_users_and_sudoers(self):
        root, stubs, _ = self.clean_run()
        passwd = (root / "etc/passwd").read_text()
        self.assertIn("nizhosetup:x:977:977", passwd)
        self.assertIn("arkasetup:x:1000", passwd)
        self.assertIn("sysfoo:x:990:990", passwd)  # the image's own user, ID free
        self.assertNotIn("clash:", passwd)  # ID 1001 taken: logged, not added
        self.assertIn("sysfoo:x:990:", (root / "etc/group").read_text())
        self.assertIn("sysfoo:!!", (root / "etc/shadow").read_text())
        shadow = {l.split(":")[0]: l.split(":") for l in (root / "etc/shadow").read_text().splitlines()}
        self.assertTrue(shadow["arkasetup"][1].startswith("!"))
        self.assertEqual(shadow["arkasetup"][7], "1")
        self.assertTrue(shadow["nizhosetup"][1].startswith("!"))
        self.assertEqual(shadow["tester"], "tester:$6$salt$hashhash:20100:0:99999:7:::".split(":"))  # the user's password line untouched
        self.assertEqual((root / "etc/sddm.conf.d/32-nizho-hide-arkasetup.conf").read_text(), "[Users]\nHideUsers=nizhosetup,arkasetup\n")
        self.assertFalse(list((root / "etc/sudoers.d").iterdir()))
        self.assertIn("the ID is taken", (root / "var/log/nizho/from-arkaos.log").read_text())
        self.assertEqual(stat.S_IMODE((root / "etc/shadow").stat().st_mode), 0o640)
        self.assertEqual((root / "etc/sddm.conf.d/kde_settings.conf").read_text(), "[Theme]\nCurrent=nizho\n[Users]\nMaximumUid=60000\n")
        self.assertEqual((root / "var/lib/nizho-firstboot-done").read_text(), "carried over from ArkaOS\n")

    def test_setup_home_is_not_made_by_useradd(self):
        root, stubs, _ = self.clean_run()
        calls = (root / "calls.log").read_text()
        self.assertRegex(calls, r"useradd -M ")
        self.assertNotIn("useradd -m ", calls)

    def test_etc_files_are_relabelled_with_restorecon(self):
        root, stubs, tmp = self.fresh()
        put(stubs, "restorecon", '#!/bin/sh\necho "restorecon $*" >> "%s/restorecon.log"\n' % tmp, 0o755)
        proc = run_script(root, stubs, NIZHO_FROM_ARKAOS_RESTORECON=str(stubs / "restorecon"))
        self.assertEqual(proc.returncode, 0, proc.stdout + proc.stderr)
        labelled = (Path(tmp) / "restorecon.log").read_text()
        for rel in ("etc/passwd", "etc/group", "etc/shadow", "etc/nizhod/nizhod.toml",
                    "etc/firewalld/firewalld.conf", "etc/nizho/from-arkaos/steps/2.done",
                    "etc/sddm.conf.d/kde_settings.conf", "etc/sddm.conf.d/32-nizho-hide-arkasetup.conf"):
            self.assertIn(str(root / rel), labelled, rel)

    def test_no_relabel_in_a_fake_root_without_the_hook(self):
        root, stubs, tmp = self.fresh()
        put(stubs, "restorecon", '#!/bin/sh\necho x >> "%s/restorecon.log"\n' % tmp, 0o755)
        self.assertEqual(run_script(root, stubs).returncode, 0)
        self.assertFalse((Path(tmp) / "restorecon.log").exists())

    def test_failed_step_does_not_stop_later_steps_and_exits_75(self):
        root, stubs, _ = self.fresh()
        put(stubs, "useradd", "#!/bin/sh\nexit 1\n", 0o755)
        proc = run_script(root, stubs)
        self.assertEqual(proc.returncode, 75, proc.stdout + proc.stderr)
        self.assertTrue((root / "etc/nizho/from-arkaos/steps/3.done").exists())
        self.assertFalse((root / "etc/systemd/resolved.conf.d/99-arkad-dot.conf").exists())
        self.assertFalse((root / "etc/nizho/from-arkaos/steps/2.done").exists())
        self.assertFalse((root / "etc/nizho/from-arkaos/done").exists())
        self.assertIn("<3>", proc.stdout)
        # the failed step is repeated at the next boot, nothing else
        put(stubs, "useradd", PYTHON + STUBS["useradd"], 0o755)
        again = run_script(root, stubs)
        self.assertEqual(again.returncode, 0, again.stdout + again.stderr)
        self.assertTrue((root / "var/lib/nizho/from-arkaos/done").exists())
        self.assertTrue((root / "etc/nizho/from-arkaos/done").exists())

    def test_crash_is_not_exit_75(self):
        root, stubs, _ = self.fresh()
        (root / "var/lib/nizho").mkdir(parents=True)
        (root / "var/lib/nizho/from-arkaos").write_text("a file where a folder should be")
        proc = run_script(root, stubs)
        self.assertNotIn(proc.returncode, (0, 75))

    def test_firefox_copy_runs_in_its_own_unit_after_the_system_one(self):
        root, stubs, tmp = self.fresh()
        put(stubs, "plym", '#!/bin/sh\necho "$*" >> "%s/plymouth.log"\n' % tmp, 0o755)
        first = run_one(root, stubs, NIZHO_FROM_ARKAOS_PLYMOUTH=str(stubs / "plym"))
        self.assertEqual(first.returncode, 0, first.stdout + first.stderr)
        self.assertFalse((root / "var/lib/nizho/from-arkaos/steps/6.done").exists())
        self.assertFalse((root / "var/lib/nizho/from-arkaos/done").exists())
        self.assertFalse((root / "var/home/tester/.local/share/nizho/firefox-profile").exists())
        second = run_one(root, stubs, "--user-files", NIZHO_FROM_ARKAOS_PLYMOUTH=str(stubs / "plym"))
        self.assertEqual(second.returncode, 0, second.stdout + second.stderr)
        self.assertTrue((root / "var/home/tester/.local/share/nizho/firefox-profile/profiles.ini").exists() or
                        (root / "var/home/tester/.local/share/nizho/firefox-profile").is_dir())
        self.assertTrue((root / "var/lib/nizho/from-arkaos/done").exists())
        shown = (Path(tmp) / "plymouth.log").read_text()
        self.assertIn("display-message --text=Copying your Firefox profile to Nizho", shown)
        self.assertIn("hide-message", shown)

    def test_unit_files_order_and_timeouts(self):
        units = SCRIPT.parent / "systemd"
        users = (units / "nizho-from-arkaos-users.service").read_text()
        system = (units / "nizho-from-arkaos.service").read_text()
        self.assertIn("After=basic.target nizho-from-arkaos.service", users)
        for name in ("systemd-user-sessions.service", "display-manager.service", "getty@tty1.service"):
            self.assertIn(name, [w for l in users.splitlines() if l.startswith("Before=") for w in l[7:].split()])
        self.assertIn("ExecStart=/usr/libexec/nizho-from-arkaos --user-files", users)
        self.assertIn("WantedBy=multi-user.target", users)
        self.assertIn("SuccessExitStatus=75", users)
        self.assertIn("TimeoutStartSec=2min", system)
        self.assertNotIn("sysinit.target", users)
        self.assertNotIn("safe", (system + users).lower())

    def test_service_treats_75_as_success_only(self):
        unit = (SCRIPT.parent / "systemd" / "nizho-from-arkaos.service").read_text()
        self.assertIn("SuccessExitStatus=75", unit)
        self.assertNotIn("SuccessExitStatus=1", unit)

    def test_existing_nizho_stamp_and_user_not_replaced(self):
        root, stubs, _ = self.fresh()
        put(root, "/var/lib/nizho-firstboot-done", "")
        with open(root / "etc/passwd", "a") as f:
            f.write("nizhosetup:x:977:977::/home/nizhosetup:/bin/bash\n")
        self.assertEqual(run_script(root, stubs).returncode, 0)
        self.assertEqual((root / "var/lib/nizho-firstboot-done").read_text(), "")
        self.assertNotIn("useradd", (root / "calls.log").read_text())

    def test_manifest_has_sha256_mode_owner(self):
        root, stubs, _ = self.clean_run()
        for e in json.loads((root / "var/lib/nizho/from-arkaos/manifest.json").read_text())["entries"]:
            self.assertEqual(len(e["sha256"]), 64)
            self.assertTrue(e["mode"].startswith("0o"))
            self.assertIn("uid", e)
            self.assertIn("gid", e)
            self.assertTrue((root / "var/lib/nizho/from-arkaos" / e["backup"]).is_file())
        self.assertEqual(stat.S_IMODE((root / "var/lib/nizho/from-arkaos").stat().st_mode), 0o700)

    # 9
    def test_nothing_happens_without_the_arkaos_stamp(self):
        root, stubs, _ = self.fresh(with_stamp=False)
        before = snapshot(root)
        proc = run_script(root, stubs)
        self.assertEqual(proc.returncode, 0)
        self.assertEqual(snapshot(root), before)
        self.assertFalse((root / "calls.log").exists())

    # round trip
    def test_round_trip_cleans_again_and_keeps_the_earlier_run(self):
        root, stubs, _ = self.clean_run()
        frm = root / "var/lib/nizho/from-arkaos"
        first_backup = sha(frm / "etc/systemd/resolved.conf.d/99-arkad-dot.conf")
        new_switch_from_arkaos(root)
        proc = run_script(root, stubs, NIZHO_FROM_ARKAOS_NOW="2026-12-21T10:00:00+0530")
        self.assertEqual(proc.returncode, 0, proc.stdout + proc.stderr)
        self.assertFalse((root / "etc/systemd/resolved.conf.d/99-arkad-dot.conf").exists())
        self.assertEqual(sha(frm / "etc/systemd/resolved.conf.d/99-arkad-dot.conf"), first_backup)  # never overwritten
        self.assertEqual((frm / "etc/systemd/resolved.conf.d/99-arkad-dot.conf.1").read_text(), "[Resolve]\nDNSOverTLS=opportunistic\n")
        self.assertTrue((frm / "done").exists() and (root / "etc/nizho/from-arkaos/done").exists())

    def test_second_switch_cleans_etc_although_step_6_was_never_finished(self):
        # the planner's scenario: boot 1 ran steps 1-5, step 6 (Firefox copy) did not finish
        root, stubs, _ = self.fresh()
        first = run_one(root, stubs)  # the system unit only
        self.assertEqual(first.returncode, 0, first.stdout + first.stderr)
        frm = root / "var/lib/nizho/from-arkaos"
        self.assertFalse((frm / "steps/6.done").exists())
        self.assertFalse((frm / "done").exists())
        self.assertTrue((root / "etc/nizho/from-arkaos/done").exists())
        self.assertFalse((root / "etc/sudoers.d/95-nizho-oobe").exists())
        # back to ArkaOS, then a new switch: a fresh /etc, the same /var
        new_switch_from_arkaos(root)
        second = run_script(root, stubs, NIZHO_FROM_ARKAOS_NOW="2026-12-21T10:00:00+0530")
        self.assertEqual(second.returncode, 0, second.stdout + second.stderr)
        self.assertFalse((root / "etc/systemd/resolved.conf.d/99-arkad-dot.conf").exists())
        self.assertFalse((root / "etc/sudoers.d/95-nizho-oobe").exists())
        self.assertFalse((root / "etc/sudoers.d/95-arkaos-oobe").exists())
        # both versions of the moved file are kept
        self.assertEqual((frm / "etc/systemd/resolved.conf.d/99-arkad-dot.conf").read_text(), "[Resolve]\nDNSOverTLS=yes\n")
        self.assertEqual((frm / "etc/systemd/resolved.conf.d/99-arkad-dot.conf.1").read_text(), "[Resolve]\nDNSOverTLS=opportunistic\n")
        self.assertTrue((root / "var/home/tester/.local/share/nizho/firefox-profile").is_dir())  # step 6 finally ran
        self.assertTrue((frm / "done").exists())
        stamps = {(frm / "run-stamp").read_text().strip(), (root / "etc/nizho/from-arkaos/run-id").read_text().strip()}
        self.assertEqual(len(stamps), 1)

    def test_a_nizho_update_keeps_its_etc_markers_and_does_nothing(self):
        root, stubs, _ = self.clean_run()
        first = snapshot(root)
        # the unit would not even start (both done files exist); a start anyway changes nothing
        self.assertEqual(run_script(root, stubs, NIZHO_FROM_ARKAOS_NOW="2026-12-21T10:00:00+0530").returncode, 0)
        self.assertEqual(snapshot(root), first)

    def test_the_unit_runs_when_either_done_is_missing_and_not_on_triggers(self):
        system = (SCRIPT.parent / "systemd" / "nizho-from-arkaos.service").read_text()
        conds = [l for l in system.splitlines() if l.startswith("ConditionPathExists=")]
        self.assertIn("ConditionPathExists=/var/lib/arkaos-firstboot-done", conds)
        self.assertIn("ConditionPathExists=|!/etc/nizho/from-arkaos/done", conds)
        self.assertIn("ConditionPathExists=|!/var/lib/nizho/from-arkaos/done", conds)
        self.assertNotIn("arkad", "\n".join(conds))
        self.assertNotIn("TRIGGERS", SCRIPT.read_text())

    def test_firefox_copy_stops_after_two_failed_tries_and_says_how_to_retry(self):
        root, stubs, tmp = self.fresh()
        fake = Path(tmp) / "runas"
        fake.write_text("#!/bin/sh\nexit 1\n")
        fake.chmod(0o755)
        frm = root / "var/lib/nizho/from-arkaos"
        self.assertEqual(run_one(root, stubs).returncode, 0)
        for n in (1, 2):
            proc = run_one(root, stubs, "--user-files", NIZHO_FROM_ARKAOS_RUNAS=str(fake))
            self.assertEqual(proc.returncode, 75, (n, proc.stdout + proc.stderr))
        third = run_one(root, stubs, "--user-files", NIZHO_FROM_ARKAOS_RUNAS=str(fake))
        self.assertEqual(third.returncode, 0, third.stdout + third.stderr)  # login is not held, and it did not try again
        self.assertIn("<3>", third.stdout)
        self.assertIn("sudo /usr/libexec/nizho-from-arkaos --user-files --retry", third.stdout)
        self.assertEqual((frm / "user-files-tries").read_text().strip(), "2")
        self.assertIn("only for users whose copy failed", third.stdout)
        fourth = run_one(root, stubs, "--user-files", NIZHO_FROM_ARKAOS_RUNAS=str(fake))
        self.assertEqual(fourth.returncode, 0)
        self.assertNotIn("<3>", fourth.stdout)
        self.assertIn("did not finish in 2 tries", fourth.stdout)
        self.assertTrue((frm / "user-files-gave-up").exists())
        self.assertFalse((frm / "steps/6.done").exists())
        # by hand it runs again and, when it works, the counter is cleared
        hand = run_one(root, stubs, "--user-files", "--retry")
        self.assertEqual(hand.returncode, 0, hand.stdout + hand.stderr)
        self.assertTrue((frm / "steps/6.done").exists())
        self.assertFalse((frm / "user-files-tries").exists())
        self.assertFalse((frm / "user-files-gave-up").exists())
        self.assertTrue((frm / "done").exists())

    def test_retry_skips_a_user_whose_copy_already_finished(self):
        root, stubs, tmp = self.fresh()
        with open(root / "etc/passwd", "a") as f:
            f.write("second:x:1002:1002::/home/second:/bin/bash\n")
        sff = root / "var/home/second/.local/share/arka-firefox/firefox"
        put(sff, "abcd.default/places.sqlite", "second history\n")
        (root / "var/home/second/.local/share/arka-firefox").chmod(0o700)
        fake = Path(tmp) / "runas"
        fake.write_text('#!/bin/sh\ncase "$*" in *home/second*) exit 1;; esac\nexec "$@"\n')
        fake.chmod(0o755)
        frm = root / "var/lib/nizho/from-arkaos"
        self.assertEqual(run_one(root, stubs).returncode, 0)
        proc = run_one(root, stubs, "--user-files", NIZHO_FROM_ARKAOS_RUNAS=str(fake))
        self.assertEqual(proc.returncode, 75, proc.stdout + proc.stderr)
        self.assertTrue((frm / "steps/6.1001.done").exists())  # first user finished
        self.assertFalse((frm / "steps/6.1002.done").exists())  # marker not written on failure
        self.assertFalse((frm / "steps/6.done").exists())
        mine = root / "var/home/tester/.local/share/nizho/firefox-profile"
        put(mine, "firefox/new-since-copy.txt", "newer than the ArkaOS copy\n")  # the live Nizho profile moved on
        live = snapshot(mine)
        hand = run_one(root, stubs, "--user-files", "--retry", NIZHO_FROM_ARKAOS_UTC="20261221T100000Z")
        self.assertEqual(hand.returncode, 0, hand.stdout + hand.stderr)
        self.assertEqual(snapshot(mine), live)  # byte for byte; nothing moved aside
        self.assertEqual([q.name for q in mine.parent.iterdir()], ["firefox-profile"])
        self.assertIn("already copied", hand.stdout)
        self.assertTrue((frm / "steps/6.1002.done").exists())
        self.assertTrue((frm / "steps/6.done").exists())

    def test_kept_profile_gets_a_marker_plain_retry_skips_it_and_user_retry_replaces_it(self):
        root, stubs, tmp = self.fresh()
        with open(root / "etc/passwd", "a") as f:
            f.write("second:x:1002:1002::/home/second:/bin/bash\n")
        put(root / "var/home/second/.local/share/arka-firefox/firefox", "abcd.default/places.sqlite", "second history\n")
        (root / "var/home/second/.local/share/arka-firefox").chmod(0o700)
        frm = root / "var/lib/nizho/from-arkaos"
        base = self.nizho_profile(root)
        self.assertEqual(run_one(root, stubs).returncode, 0)
        first = run_one(root, stubs, "--user-files")
        self.assertEqual(first.returncode, 0, first.stdout + first.stderr)
        self.assertIn("kept the Nizho Firefox profile", first.stdout)
        self.assertTrue((frm / "steps/6.1001.done").exists())  # kept -> done
        before = snapshot(base)
        plain = run_one(root, stubs, "--user-files", "--retry")
        self.assertEqual(plain.returncode, 0, plain.stdout + plain.stderr)
        self.assertEqual(snapshot(base), before)  # byte for byte
        self.assertEqual([q.name for q in base.parent.iterdir()], ["firefox-profile"])
        one = run_one(root, stubs, "--user-files", "--retry", "--user", "tester", NIZHO_FROM_ARKAOS_UTC="20261221T100000Z")
        self.assertEqual(one.returncode, 0, one.stdout + one.stderr)
        aside = base.parent / "firefox-profile.nizho-20261221T100000Z"
        self.assertEqual(snapshot(aside), before)  # the old Nizho profile, not deleted
        self.assertEqual(snapshot(base), snapshot(root / "var/home/tester/.local/share/arka-firefox"))
        self.assertIn(str(base.parent), one.stdout)

    def test_retry_user_refuses_unknown_and_system_users(self):
        root, stubs, _ = self.fresh()
        self.assertEqual(run_one(root, stubs).returncode, 0)
        for name in ("nosuch", "root", "arkasetup", "../tester"):
            proc = run_one(root, stubs, "--user-files", "--retry", "--user", name)
            self.assertEqual(proc.returncode, 2, name)
            self.assertIn("not a normal user", proc.stderr)
        self.assertFalse((root / "var/home/tester/.local/share/nizho").exists())

    def nizho_profile(self, root):
        base = root / "var/home/tester/.local/share/nizho/firefox-profile"
        put(base, "firefox/n.default/places.sqlite", "nizho history\n")
        put(base, "firefox/n.default/key4.db", "nizho keys\n")
        return base

    def test_retry_moves_an_existing_nizho_profile_aside_never_deletes_it(self):
        root, stubs, _ = self.fresh()
        base = self.nizho_profile(root)
        before = snapshot(base)
        self.assertEqual(run_one(root, stubs).returncode, 0)
        proc = run_one(root, stubs, "--user-files", "--retry", "--user", "tester", NIZHO_FROM_ARKAOS_UTC="20261221T100000Z")
        self.assertEqual(proc.returncode, 0, proc.stdout + proc.stderr)
        aside = root / "var/home/tester/.local/share/nizho/firefox-profile.nizho-20261221T100000Z"
        self.assertEqual(snapshot(aside), before)  # the same tree, byte for byte
        self.assertIn("moved the existing Nizho Firefox profile aside to firefox-profile.nizho-20261221T100000Z", proc.stdout)
        arka = root / "var/home/tester/.local/share/arka-firefox"
        self.assertEqual(snapshot(base), snapshot(arka))
        self.assertTrue((root / "var/lib/nizho/from-arkaos/steps/6.1001.done").exists())

    def test_retry_refuses_while_firefox_is_open(self):
        root, stubs, _ = self.fresh()
        base = self.nizho_profile(root)
        (base / "firefox/n.default/lock").symlink_to("127.0.0.1:+%d" % os.getpid())
        before = snapshot(base)
        self.assertEqual(run_one(root, stubs).returncode, 0)
        proc = run_one(root, stubs, "--user-files", "--retry", "--user", "tester")
        self.assertEqual(proc.returncode, 75, proc.stdout + proc.stderr)
        self.assertIn("Close Firefox first", proc.stdout)
        self.assertEqual(snapshot(base), before)
        self.assertEqual([p.name for p in (base.parent).iterdir()], ["firefox-profile"])
        self.assertFalse((root / "var/lib/nizho/from-arkaos/steps/6.done").exists())

    def test_failed_tries_say_next_boot_only_while_another_automatic_try_is_left(self):
        root, stubs, tmp = self.fresh()
        fake = Path(tmp) / "runas"
        fake.write_text("#!/bin/sh\nexit 1\n")
        fake.chmod(0o755)
        cmd = "sudo /usr/libexec/nizho-from-arkaos --user-files --retry"
        self.assertEqual(run_one(root, stubs).returncode, 0)
        first = run_one(root, stubs, "--user-files", NIZHO_FROM_ARKAOS_RUNAS=str(fake))
        self.assertEqual(first.returncode, 75)
        self.assertIn("tried again at the next boot", first.stdout)
        self.assertNotIn(cmd, first.stdout)
        last = run_one(root, stubs, "--user-files", NIZHO_FROM_ARKAOS_RUNAS=str(fake))
        self.assertEqual(last.returncode, 75)
        self.assertNotIn("tried again at the next boot", last.stdout)
        self.assertIn("close Firefox and run: " + cmd, last.stdout)
        hand = run_one(root, stubs, "--user-files", "--retry", NIZHO_FROM_ARKAOS_RUNAS=str(fake))
        self.assertEqual(hand.returncode, 75)
        self.assertNotIn("tried again at the next boot", hand.stdout)
        self.assertIn("close Firefox and run: " + cmd, hand.stdout)

    def test_a_stale_parentlock_after_a_crash_does_not_stop_a_retry(self):
        root, stubs, _ = self.fresh()
        base = self.nizho_profile(root)
        put(base, "firefox/n.default/.parentlock", "")
        self.assertEqual(run_one(root, stubs).returncode, 0)
        proc = run_one(root, stubs, "--user-files", "--retry", "--user", "tester", NIZHO_FROM_ARKAOS_UTC="20261221T100000Z")
        self.assertEqual(proc.returncode, 0, proc.stdout + proc.stderr)
        self.assertTrue((root / "var/home/tester/.local/share/nizho/firefox-profile.nizho-20261221T100000Z").is_dir())

    def test_a_held_parentlock_stops_a_retry(self):
        import subprocess as sp
        root, stubs, _ = self.fresh()
        base = self.nizho_profile(root)
        put(base, "firefox/n.default/.parentlock", "")
        before = snapshot(base)
        self.assertEqual(run_one(root, stubs).returncode, 0)
        holder = sp.Popen([sys.executable, "-c", "import fcntl,sys,time\n"
                           "f=open(sys.argv[1],'r+'); fcntl.lockf(f, fcntl.LOCK_EX)\nprint('held', flush=True); time.sleep(60)",
                           str(base / "firefox/n.default/.parentlock")], stdout=sp.PIPE, text=True)
        try:
            self.assertEqual(holder.stdout.readline().strip(), "held")
            proc = run_one(root, stubs, "--user-files", "--retry", "--user", "tester")
        finally:
            holder.kill()
            holder.wait()
            holder.stdout.close()
        self.assertEqual(proc.returncode, 75, proc.stdout + proc.stderr)
        self.assertIn("Close Firefox first", proc.stdout)
        self.assertEqual(snapshot(base), before)
        self.assertEqual([p.name for p in base.parent.iterdir()], ["firefox-profile"])

    def test_a_failed_copy_after_the_aside_rename_puts_the_nizho_profile_back(self):
        root, stubs, _ = self.fresh()
        base = self.nizho_profile(root)
        before = snapshot(base)
        unreadable = root / "var/home/tester/.local/share/arka-firefox/firefox/abcd.default/key4.db"
        self.assertEqual(run_one(root, stubs).returncode, 0)
        # run_one made the copy already; remove it so the retry has something to move aside
        shutil.rmtree(base)
        base = self.nizho_profile(root)
        os.chmod(unreadable, 0)
        try:
            proc = run_one(root, stubs, "--user-files", "--retry", "--user", "tester", NIZHO_FROM_ARKAOS_UTC="20261221T100000Z")
        finally:
            os.chmod(unreadable, 0o600)
        self.assertEqual(proc.returncode, 75, proc.stdout + proc.stderr)
        self.assertIn("put back where it was", proc.stdout)
        self.assertEqual(snapshot(base), before)
        self.assertEqual([p.name for p in base.parent.iterdir()], ["firefox-profile"])
        self.assertTrue(unreadable.exists())

    def test_without_retry_an_existing_nizho_profile_is_kept(self):
        root, stubs, _ = self.fresh()
        base = self.nizho_profile(root)
        before = snapshot(base)
        proc = run_script(root, stubs)
        self.assertEqual(proc.returncode, 0, proc.stdout + proc.stderr)
        self.assertEqual(snapshot(base), before)
        self.assertEqual([p.name for p in base.parent.iterdir()], ["firefox-profile"])

    def test_a_repeated_stamp_gets_a_suffix_and_its_own_backup_folder(self):
        root, stubs, _ = self.clean_run()
        frm = root / "var/lib/nizho/from-arkaos"
        stamp = (frm / "first-run-stamp").read_text().strip()
        new_switch_from_arkaos(root, "[Resolve]\nDNSOverTLS=yes\n")
        self.assertEqual(run_script(root, stubs).returncode, 0)  # the same fixed NOW again
        self.assertEqual((frm / "run-stamp").read_text().strip(), stamp + "-2")
        self.assertTrue((frm / "runs" / ("files-%s-2" % stamp) / "etc/passwd").exists())
        new_switch_from_arkaos(root, "[Resolve]\nDNSOverTLS=yes\n")
        self.assertEqual(run_script(root, stubs).returncode, 0)
        self.assertEqual((frm / "run-stamp").read_text().strip(), stamp + "-3")

    # N3
    def session_home(self, tmp, kdeglobals="[General]\nColorScheme=ArkaOSLight\n"):
        home = Path(tmp) / "h"
        put(home, ".config/kdeglobals", kdeglobals)
        put(home, ".config/plasma-org.kde.plasma.desktop-appletsrc", "applets\n")
        put(home, ".config/plasmashellrc", "psh\n")
        put(home, ".config/plasmarc", "theme\n")
        put(home, ".config/kscreenlockerrc", "lock\n")
        put(home, ".config/kwinrc", "kwin\n")
        put(home, ".config/crystal-dock/KDE/panel_1.conf", "dock\n")
        put(home, ".config/autostart/arka-privacy-dots.desktop", "[Desktop Entry]\n")
        put(home, ".config/autostart/other.desktop", "[Desktop Entry]\n")
        put(home, ".config/nizho-look", "light\n")
        put(home, ".config/arka-accent", "blue\n")
        put(home, "Documents/x.txt", "mine\n")
        stubs = Path(tmp) / "sb"
        stubs.mkdir()
        put(stubs, "firstrun", '#!/bin/sh\necho "firstrun" >> "%s/log"\n' % tmp, 0o755)
        put(stubs, "apply", '#!/bin/sh\necho "apply $*" >> "%s/log"\n' % tmp, 0o755)
        put(Path(tmp), "accents.list", "# name hex\ngreen #4DB491\nblue #4F86FF\n")
        return home, stubs

    def run_session(self, tmp, home, stubs, utc="20261220T100000Z", arg="--session"):
        env = {"PATH": "/usr/bin:/bin", "HOME": str(home), "NIZHO_FROM_ARKAOS_UTC": utc, "NIZHO_PLASMA_FIRSTRUN": str(stubs / "firstrun"),
               "NIZHO_APPLY_LOOK": str(stubs / "apply"), "NIZHO_ACCENTS_LIST": str(Path(tmp) / "accents.list")}
        return subprocess.run([sys.executable, "-I", str(SCRIPT), arg], env=env, capture_output=True, text=True)

    def test_files_saved_before_plasma_starts_are_kept_when_plasmashell_rewrites_them(self):
        with tempfile.TemporaryDirectory() as tmp:
            home, stubs = self.session_home(tmp)
            config = home / ".config"
            originals = {rel: sha(config / rel) for rel in ("plasma-org.kde.plasma.desktop-appletsrc", "plasmashellrc")}
            proc = self.run_session(tmp, home, stubs, arg="--session-save")
            self.assertEqual(proc.returncode, 0, proc.stderr)
            state = home / ".local/share/nizho/from-arkaos"
            name = "config-20261220T100000Z"
            self.assertEqual(os.readlink(state / "config-latest"), name)
            self.assertEqual((state / (name + ".saved")).read_text(), name + "\n")
            self.assertEqual((state / "run-open").read_text(), name + "\n")
            self.assertFalse((state / "session.done").exists())
            self.assertFalse((Path(tmp) / "log").exists())  # the look is not applied before Plasma starts
            # plasmashell starts: it rewrites its files and makes a new one
            (config / "plasma-org.kde.plasma.desktop-appletsrc").write_text("[Containments][1][Applets][9]\nplugin=org.nizho.statuspill\n")
            (config / "plasmashellrc").write_text("[PlasmaViews]\nnizho=1\n")
            (config / "kwinrc").unlink()
            (config / "kwinrc").write_text("[Nizho]\nmade=by kwin\n")
            proc = self.run_session(tmp, home, stubs)
            self.assertEqual(proc.returncode, 0, proc.stderr)
            saved = state / name
            for rel, digest in originals.items():
                self.assertEqual(sha(saved / rel), digest, rel)
            self.assertNotIn("made=by kwin", (saved / "kwinrc").read_text())
            self.assertEqual((Path(tmp) / "log").read_text().splitlines(), ["firstrun", "apply light blue"])
            self.assertEqual((state / "session.done").read_text(), name + "\n")
            self.assertFalse((state / "run-open").exists())

    def test_a_file_plasma_makes_after_the_early_save_is_not_copied(self):
        with tempfile.TemporaryDirectory() as tmp:
            home, stubs = self.session_home(tmp)
            (home / ".config/kscreenlockerrc").unlink()
            self.assertEqual(self.run_session(tmp, home, stubs, arg="--session-save").returncode, 0)
            state = home / ".local/share/nizho/from-arkaos"
            self.assertFalse((state / "config-latest/kscreenlockerrc").exists())
            (home / ".config/kscreenlockerrc").write_text("[Greeter]\nTheme=nizho\n")
            self.assertEqual(self.run_session(tmp, home, stubs).returncode, 0)
            # saved before Plasma: a file Plasma made afterwards is Nizho's, not ArkaOS's, so it is not copied
            self.assertFalse((state / "config-latest/kscreenlockerrc").exists())

    def test_session_save_does_nothing_on_a_nizho_desktop(self):
        with tempfile.TemporaryDirectory() as tmp:
            home, stubs = self.session_home(tmp)
            (home / ".config/kdeglobals").write_text("[KDE]\nLookAndFeelPackage=org.nizho.dark\n")
            before = snapshot(home)
            self.assertEqual(self.run_session(tmp, home, stubs, arg="--session-save").returncode, 0)
            self.assertEqual(snapshot(home), before)

    def test_plasma_env_script_is_quiet_guarded_and_installed(self):
        env = (ROOT / "system/plasma-env/nizho-from-arkaos.sh").read_text()
        self.assertIn("[ -e /var/lib/arkaos-firstboot-done ]", env)
        self.assertIn("/usr/libexec/nizho-from-arkaos --session-save </dev/null >/dev/null 2>&1 || :", env)
        code = [l for l in env.splitlines() if l.strip() and not l.lstrip().startswith("#")]
        self.assertFalse([l for l in code if re.match(r"\s*(export\s+)?[A-Za-z_][A-Za-z0-9_]*=", l)], "sets a variable")
        self.assertIn("COPY system/plasma-env/nizho-from-arkaos.sh /etc/xdg/plasma-workspace/env/nizho-from-arkaos.sh",
                      (ROOT / "Containerfile").read_text())
        with tempfile.TemporaryDirectory() as tmp:
            out = subprocess.run(["sh", "-c", ". \"$1\"; env -0 | wc -c", "sh", str(ROOT / "system/plasma-env/nizho-from-arkaos.sh")],
                                 capture_output=True, text=True, env={"PATH": "/usr/bin:/bin"})
            self.assertEqual(out.returncode, 0)
            self.assertEqual(out.stderr, "")

    def test_session_copies_then_applies_then_marks(self):
        with tempfile.TemporaryDirectory() as tmp:
            home, stubs = self.session_home(tmp)
            before = snapshot(home)
            proc = self.run_session(tmp, home, stubs)
            self.assertEqual(proc.returncode, 0, proc.stderr)
            state = home / ".local/share/nizho/from-arkaos"
            self.assertEqual(os.readlink(state / "config-latest"), "config-20261220T100000Z")
            saved = state / "config-latest"
            for rel in ("kdeglobals", "plasma-org.kde.plasma.desktop-appletsrc", "plasmashellrc", "plasmarc", "kscreenlockerrc", "kwinrc", "crystal-dock/KDE/panel_1.conf", "autostart/arka-privacy-dots.desktop"):
                self.assertEqual(sha(saved / rel), sha(home / ".config" / rel), rel)
            self.assertFalse((saved / "autostart/other.desktop").exists())
            self.assertEqual((Path(tmp) / "log").read_text().splitlines(), ["firstrun", "apply light blue"])
            self.assertTrue((state / "session.done").exists())
            self.assertFalse((state / "run-open").exists())
            after = snapshot(home)
            for rel, old in before.items():
                if old[0] == "file":
                    self.assertEqual(after[rel], old, rel)
            # second run does nothing
            second = snapshot(home)
            self.assertEqual(self.run_session(tmp, home, stubs).returncode, 0)
            self.assertEqual(snapshot(home), second)
            self.assertEqual((Path(tmp) / "log").read_text().splitlines(), ["firstrun", "apply light blue"])

    def test_session_runs_again_when_the_marker_names_the_last_session(self):
        with tempfile.TemporaryDirectory() as tmp:
            home, stubs = self.session_home(tmp)
            self.assertEqual(self.run_session(tmp, home, stubs).returncode, 0)
            self.assertEqual(self.run_session(tmp, home, stubs).returncode, 0)
            self.assertEqual((Path(tmp) / "log").read_text().splitlines(), ["firstrun", "apply light blue"])
            state = home / ".local/share/nizho/from-arkaos"
            marker = home / ".local/share/arkaos/back-from-nizho.done"
            # a marker that names another folder: nothing
            put(home, ".local/share/arkaos/back-from-nizho.done", "config-20200101T000000Z\n")
            self.assertEqual(self.run_session(tmp, home, stubs, utc="20261221T100000Z").returncode, 0)
            self.assertEqual(len(list(state.glob("config-2*"))), 1)
            # the marker equals session.done: a new folder
            marker.write_text("config-20261220T100000Z\n")
            self.assertEqual(self.run_session(tmp, home, stubs, utc="20261221T100000Z").returncode, 0)
            self.assertEqual(os.readlink(state / "config-latest"), "config-20261221T100000Z")
            self.assertEqual((Path(tmp) / "log").read_text().splitlines(), ["firstrun", "apply light blue"] * 2)

    def test_a_desktop_that_did_not_answer_is_set_up_at_the_next_sign_in(self):
        with tempfile.TemporaryDirectory() as tmp:
            home, stubs = self.session_home(tmp)
            state = home / ".local/share/nizho/from-arkaos"
            real = (stubs / "firstrun").read_text()
            put(stubs, "firstrun", real + "exit 1\n", 0o755)
            self.assertEqual(self.run_session(tmp, home, stubs).returncode, 1)
            self.assertFalse((state / "session.done").exists())
            put(stubs, "firstrun", real, 0o755)
            self.assertEqual(self.run_session(tmp, home, stubs, utc="20261225T100000Z").returncode, 0)
            self.assertTrue((state / "session.done").exists())
            self.assertEqual(len(list(state.glob("config-2*"))), 1, "the same run goes on")
            self.assertEqual((Path(tmp) / "log").read_text().splitlines(), ["firstrun", "firstrun", "apply light blue"])

    def test_file_times_decide_nothing(self):
        for past in (True, False):
            with tempfile.TemporaryDirectory() as tmp:
                home, stubs = self.session_home(tmp)
                state = home / ".local/share/nizho/from-arkaos"
                self.run_session(tmp, home, stubs)
                marker = put(home, ".local/share/arkaos/back-from-nizho.done", "config-other\n")
                for path in (marker, state / "session.done"):
                    os.utime(path, (1, 1) if past else (4102444800, 4102444800))
                self.assertEqual(self.run_session(tmp, home, stubs, utc="20261221T100000Z").returncode, 0)
                self.assertEqual(len(list(state.glob("config-2*"))), 1, past)  # still one folder: the names differ
                marker.write_text("config-20261220T100000Z\n")
                for path in (marker, state / "session.done"):
                    os.utime(path, (4102444800, 4102444800) if past else (1, 1))
                self.assertEqual(self.run_session(tmp, home, stubs, utc="20261221T100000Z").returncode, 0)
                self.assertEqual(len(list(state.glob("config-2*"))), 2, past)  # the names are equal: runs again

    def test_open_run_equal_to_the_marker_starts_a_new_folder_else_continues(self):
        with tempfile.TemporaryDirectory() as tmp:
            home, stubs = self.session_home(tmp)
            state = home / ".local/share/nizho/from-arkaos"
            self.run_session(tmp, home, stubs)
            (state / "session.done").unlink()
            put(state, "run-open", "config-20261220T100000Z\n")
            # open differs from the marker: continue in the same folder
            put(home, ".local/share/arkaos/back-from-nizho.done", "config-other\n")
            self.assertEqual(self.run_session(tmp, home, stubs, utc="20261221T100000Z").returncode, 0)
            self.assertEqual(sorted(p.name for p in state.glob("config-2*")), ["config-20261220T100000Z"])
            # open equals the marker: ArkaOS already restored from it, so this is a new switch, a new folder
            put(state, "run-open", "config-20261220T100000Z\n")
            put(home, ".local/share/arkaos/back-from-nizho.done", "config-20261220T100000Z\n")
            self.assertEqual(self.run_session(tmp, home, stubs, utc="20261222T100000Z").returncode, 0)
            self.assertEqual(sorted(p.name for p in state.glob("config-2*")), ["config-20261220T100000Z", "config-20261222T100000Z"])
            self.assertEqual((state / "session.done").read_text().strip(), "config-20261222T100000Z")

    def test_double_round_trip_keeps_every_desktop_copy(self):
        with tempfile.TemporaryDirectory() as tmp:
            home, stubs = self.session_home(tmp)
            state = home / ".local/share/nizho/from-arkaos"
            self.assertEqual(self.run_session(tmp, home, stubs, utc="20261220T100000Z").returncode, 0)
            self.assertEqual((state / "config-latest/kwinrc").read_text(), "kwin\n")
            # back on ArkaOS the user changed the desktop; ArkaOS put its desktop back and marked it
            put(home, ".config/kwinrc", "kwin changed on ArkaOS\n")
            put(home, ".config/kdeglobals", "[General]\nColorScheme=ArkaOSLight\n# round two\n")
            put(home, ".local/share/arkaos/back-from-nizho.done", "config-20261220T100000Z\n")
            self.assertEqual(self.run_session(tmp, home, stubs, utc="20261221T100000Z").returncode, 0)
            self.assertEqual(os.readlink(state / "config-latest"), "config-20261221T100000Z")
            self.assertEqual((state / "config-latest/kwinrc").read_text(), "kwin changed on ArkaOS\n")
            self.assertIn("round two", (state / "config-latest/kdeglobals").read_text())
            # the first copy is still there, unchanged
            self.assertEqual((state / "config-20261220T100000Z/kwinrc").read_text(), "kwin\n")
            self.assertNotIn("round two", (state / "config-20261220T100000Z/kdeglobals").read_text())
            self.assertEqual((state / "session.done").read_text().strip(), "config-20261221T100000Z")
            self.assertEqual(sorted(p.name for p in state.glob("config-*")), ["config-20261220T100000Z", "config-20261221T100000Z", "config-latest"])
            # a second run in the same second does not reuse a folder
            put(home, ".local/share/arkaos/back-from-nizho.done", "config-20261221T100000Z\n")
            self.assertEqual(self.run_session(tmp, home, stubs, utc="20261221T100000Z").returncode, 0)
            self.assertEqual(os.readlink(state / "config-latest"), "config-20261221T100000Z-2")

    def test_dns_server_must_be_text(self):
        root, stubs, _ = self.fresh(arkad=ARKAD_TOML.replace('server = "1.1.1.1"', "server = 9"))
        self.assertEqual(run_script(root, stubs).returncode, 0)
        import tomllib
        self.assertEqual(tomllib.loads((root / "etc/nizhod/nizhod.toml").read_text())["dns"]["server"], "9.9.9.9")

    def test_a_users_exit_137_is_a_failed_user_not_a_crash(self):
        root, stubs, tmp = self.fresh()
        fake = Path(tmp) / "runas"
        fake.write_text("#!/bin/sh\nexit 137\n")
        fake.chmod(0o755)
        proc = run_script(root, stubs, NIZHO_FROM_ARKAOS_RUNAS=str(fake))
        self.assertEqual(proc.returncode, 75, proc.stdout + proc.stderr)
        self.assertIn("failed (exit 137)", proc.stdout)

    def test_second_run_keeps_a_backup_of_each_edit(self):
        root, stubs, _ = self.clean_run()
        frm = root / "var/lib/nizho/from-arkaos"
        first_passwd = sha(frm / "etc/passwd")
        edited_after_first = (root / "etc/passwd").read_bytes()
        new_switch_from_arkaos(root, "[Resolve]\nDNSOverTLS=yes\n")
        proc = run_script(root, stubs, NIZHO_FROM_ARKAOS_NOW="2026-12-21T10:00:00+0530")
        self.assertEqual(proc.returncode, 0, proc.stdout + proc.stderr)
        self.assertEqual(sha(frm / "etc/passwd"), first_passwd)
        per_run = list((frm / "runs").glob("files-*/etc/passwd"))
        self.assertEqual(len(per_run), 1)
        self.assertEqual(per_run[0].read_bytes(), edited_after_first)

    def test_session_ignores_non_arkaos_desktop(self):
        with tempfile.TemporaryDirectory() as tmp:
            home, stubs = self.session_home(tmp, kdeglobals="[General]\nColorScheme=Nizho\n[KDE]\nLookAndFeelPackage=org.nizho.dark.desktop\n")
            before = snapshot(home)
            self.assertEqual(self.run_session(tmp, home, stubs).returncode, 0)
            self.assertEqual(snapshot(home), before)
            self.assertFalse((Path(tmp) / "log").exists())

    def test_session_does_not_pass_unknown_accent(self):
        with tempfile.TemporaryDirectory() as tmp:
            home, stubs = self.session_home(tmp)
            put(home, ".config/arka-accent", "magenta; rm -rf\n")
            self.assertEqual(self.run_session(tmp, home, stubs).returncode, 0)
            self.assertEqual((Path(tmp) / "log").read_text().splitlines(), ["firstrun"])

    def test_session_power_cut_before_marker_reruns_without_loss(self):
        with tempfile.TemporaryDirectory() as tmp:
            home, stubs = self.session_home(tmp)
            self.run_session(tmp, home, stubs)
            saved = home / ".local/share/nizho/from-arkaos"
            (saved / "session.done").unlink()
            put(saved, "run-open", "config-20261220T100000Z\n")  # what a run cut before its end leaves
            put(home, ".config/kwinrc", "changed after the first copy\n")
            self.assertEqual(self.run_session(tmp, home, stubs, utc="20261220T110000Z").returncode, 0)
            self.assertEqual((saved / "config-latest/kwinrc").read_text(), "kwin\n")  # the cut run is continued in its own folder: the first saved ArkaOS copy is kept
            self.assertEqual(len(list(saved.glob("config-2*"))), 1)
            self.assertTrue((saved / "session.done").exists())


if __name__ == "__main__":
    sys.dont_write_bytecode = True
    unittest.main()
