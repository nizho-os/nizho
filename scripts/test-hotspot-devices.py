#!/usr/bin/env python3
"""The hotspot devices helper against fake nmcli, iw, nft and a fake wpa_supplicant control socket.

    python3 -I scripts/test-hotspot-devices.py

Nothing here touches this computer's network: the helper runs unprivileged on a folder of its own. The
last class loads the rules with the real nft and pings across a veth pair, inside a network namespace of
its own (`unshare -Un`); it is skipped where that is not allowed.
"""
import json
import os
import shutil
import signal
import socket
import stat
import subprocess
import sys
import tempfile
import threading
import time
import unittest
import xml.etree.ElementTree as ET
from pathlib import Path

REPO = Path(__file__).resolve().parent.parent
HELPER = REPO / "system" / "nizho-hotspot-devices"
POLICY = REPO / "system" / "polkit" / "org.nizho.hotspot-devices.policy"

UUID = "11111111-2222-3333-4444-555555555555"
UUID2 = "99999999-2222-3333-4444-555555555555"
A = "02:00:00:00:00:0a"
B = "02:00:00:00:00:0b"

# One fake for nmcli, iw and nft, told apart by $0. Everything it prints comes from files the test wrote,
# byte for byte, so a test can make any of them say anything.
FAKE = r'''#!/usr/bin/python3 -I
import json, os, sys, time
d = os.environ["FAKE_DIR"]
me = os.path.basename(sys.argv[0])
a = sys.argv[1:]
with open(os.path.join(d, "log"), "a") as f:
    f.write(me + " " + " ".join(a) + "\n")
if os.environ.get("FAKE_FAIL") == me:
    sys.exit(1)
def out(name):
    try:
        sys.stdout.buffer.write(open(os.path.join(d, name), "rb").read())
    except FileNotFoundError:
        sys.exit(1)
if me == "nmcli":
    # The test itself has gone (killed, or its time was up): the hotspot is off, so a watcher it left ends by itself.
    if not os.path.exists("/proc/" + open(os.path.join(d, "test-pid")).read()):
        sys.exit(0)
    fields = a[a.index("-f") + 1].split(",")
    if a[-1] == "--active":
        out("active")
    else:
        try:
            profile = json.load(open(os.path.join(d, "profile-" + a[-1])))
        except FileNotFoundError:
            sys.exit(10)
        sys.stdout.write("".join(f"{k}:{profile[k]}\n" for k in fields))
elif me == "systemd-run":
    import subprocess
    if os.environ.get("FAKE_FAIL") == "systemd-run" or a[-1] != "watch":
        sys.exit(1)
    env = json.load(open(os.path.join(d, "watch-env")))
    p = subprocess.Popen(["/usr/bin/python3", "-I", a[-2], "watch"], env=env, stdin=subprocess.DEVNULL,
                         stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, start_new_session=True)
    with open(os.path.join(d, "watch-pids"), "a") as f:
        f.write(f"{p.pid}\n")
elif me == "iw":
    out(("info-" if a[2] == "info" else "stations-") + a[1])
elif me == "nft":
    text = sys.stdin.read()
    with open(os.path.join(d, "nft-log"), "a") as f:
        f.write(text + "\n----\n")
    if os.environ.get("FAKE_NFT_SLEEP"):
        open(os.path.join(d, "nft-started"), "w").close()
        time.sleep(float(os.environ["FAKE_NFT_SLEEP"]))
    if os.environ.get("FAKE_FAIL") == "nft-load" or os.path.exists(os.path.join(d, "nft-fails")):
        sys.exit(1)
    for table in ("nizho_hotspot", "nizho_hotspot_first"):
        if f"delete table netdev {table}\n" in text:
            path = os.path.join(d, "table-" + table)
            body = text.split(f"table netdev {table} {{\n")
            if len(body) == 2:
                open(path, "w").write(body[1])
            elif os.path.exists(path):
                os.unlink(path)
'''


class ControlSocket(threading.Thread):
    """Stands in for wpa_supplicant's per-card control socket. Keeps a deny list; a denied station leaves."""

    def __init__(self, path, stations_file, kicks=True, reply=b"OK\n", noise=False):
        super().__init__(daemon=True)
        self.path, self.stations_file, self.kicks, self.reply, self.noise = path, stations_file, kicks, reply, noise
        self.commands, self.denied, self.accepted, self.senders = [], set(), set(), []
        self.sock = socket.socket(socket.AF_UNIX, socket.SOCK_DGRAM)
        self.sock.bind(str(path))
        self.sock.settimeout(0.1)
        self.stop = False
        self.start()

    def run(self):
        while not self.stop:
            try:
                data, sender = self.sock.recvfrom(4096)
            except socket.timeout:
                continue
            except OSError:
                return
            text = data.decode()
            self.commands.append(text)
            self.senders.append(sender)
            words = text.split()
            if words[:2] == ["DENY_ACL", "ADD_MAC"]:
                self.denied.add(words[2])
                if self.kicks:
                    write_stations(self.stations_file, [m for m in read_stations(self.stations_file) if m != words[2]])
            elif words[:2] == ["DENY_ACL", "DEL_MAC"]:
                self.denied.discard(words[2])
            elif words[:2] == ["ACCEPT_ACL", "ADD_MAC"]:
                self.accepted.add(words[2])
            try:
                if self.noise:
                    self.sock.sendto(b"<3>AP-STA-DISCONNECTED 02:00:00:00:00:0a", sender)
                if self.reply is not None:  # None: a socket that never answers
                    self.sock.sendto(self.reply, sender)
            except OSError:
                pass

    def close(self):
        self.stop = True
        self.join()
        self.sock.close()


def write_stations(path, macs, iface="wlan0", extra="", not_authorized=()):
    """The first one has been joined longest. `not_authorized`: associated, but the password not passed."""
    text = "".join(f"Station {m} (on {iface})\n\tinactive time:\t10 ms\n"
                   f"\tauthorized:\t{'no' if m in not_authorized else 'yes'}\n\tauthenticated:\tyes\n"
                   f"\tconnected time:\t{60 * (len(macs) - i)} seconds\n" for i, m in enumerate(macs))
    Path(path).write_text(text + extra)


def read_stations(path):
    return [line.split()[1] for line in Path(path).read_text().splitlines() if line.startswith("Station ")]


class Base(unittest.TestCase):
    def setUp(self):
        self._tmp = tempfile.TemporaryDirectory(prefix="nzh-", dir="/tmp")
        self.dir = Path(self._tmp.name)
        self.root = self.dir / "root"
        for sub in ("etc/nizho", "run/wpa_supplicant", "var/lib/NetworkManager", "sys/class/net/wlan0/phy80211",
                    "sys/class/net/wlan1/phy80211", "sys/class/net/eth0", "proc/net"):
            (self.root / sub).mkdir(parents=True)
        for name in ("nmcli", "iw", "nft", "systemd-run"):
            f = self.dir / name
            f.write_text(FAKE)
            f.chmod(0o755)
        (self.dir / "test-pid").write_text(str(os.getpid()))
        self.list = self.root / "etc/nizho/hotspot-blocked"
        self.stations = self.dir / "stations-wlan0"
        self.sockets = []
        self.hotspot_on()
        write_stations(self.stations, [A, B])

    def tearDown(self):
        self.stop_watchers()
        for s in self.sockets:
            s.close()
        self._tmp.cleanup()

    def stop_watchers(self):
        """End the watchers this test's fake systemd-run started (nothing else)."""
        f = self.dir / "watch-pids"
        for pid in (f.read_text().split() if f.exists() else []):
            # Each watcher leads its own process group: what it had just started goes with it, and is waited for, or it
            # could still write into the folder while that is removed.
            end = time.monotonic() + 5
            while time.monotonic() < end:
                try:
                    os.killpg(int(pid), signal.SIGKILL)
                except OSError:
                    break
                time.sleep(0.02)
        f.unlink(missing_ok=True)

    def stop_fake_nft(self):
        """End the sleeping fake nft a test started (found by this test's own folder)."""
        for entry in Path("/proc").iterdir():
            try:
                if entry.name.isdigit() and str(self.dir / "nft").encode() in (entry / "cmdline").read_bytes():
                    os.kill(int(entry.name), signal.SIGKILL)
            except OSError:
                pass

    def watchers(self):
        f = self.dir / "watch-pids"
        alive = []
        for pid in (f.read_text().split() if f.exists() else []):
            try:
                os.kill(int(pid), 0)
                if "Z" not in Path(f"/proc/{pid}/stat").read_text().split(")")[-1].split()[0]:
                    alive.append(int(pid))
            except OSError:
                pass
        return alive

    def wait_for(self, what, seconds=5):
        end = time.time() + seconds
        while time.time() < end:
            if what():
                return True
            time.sleep(0.05)
        return what()

    def hotspot_on(self, name="Nizho Hotspot", iface="wlan0", uuid=UUID):
        (self.dir / "active").write_text(f"{uuid}:802-11-wireless:{iface}\n"
                                         "22222222-2222-3333-4444-555555555555:802-3-ethernet:eth0\n")
        self.profile(uuid, mode="ap", method="shared", name=name)
        (self.dir / f"info-{iface}").write_text(f"Interface {iface}\n\tifindex 3\n\tssid Nizho-4821\n\ttype AP\n")

    def hotspot_off(self):
        (self.dir / "active").write_text("22222222-2222-3333-4444-555555555555:802-3-ethernet:eth0\n")

    def profile(self, uuid, mode, method, name):
        (self.dir / f"profile-{uuid}").write_text(json.dumps(
            {"802-11-wireless.mode": mode, "ipv4.method": method, "connection.id": name}))

    def control(self, iface="wlan0", **kw):
        s = ControlSocket(self.root / "run/wpa_supplicant" / iface, self.dir / f"stations-{iface}", **kw)
        self.sockets.append(s)
        return s

    def env(self, **extra):
        e = {"FAKE_DIR": str(self.dir), "NIZHO_HOTSPOT_TEST": "1", "NIZHO_HOTSPOT_ROOT": str(self.root),
             "NIZHO_NMCLI": str(self.dir / "nmcli"), "NIZHO_IW": str(self.dir / "iw"),
             "NIZHO_NFT": str(self.dir / "nft"), "NIZHO_SYSTEMD_RUN": str(self.dir / "systemd-run"),
             "NIZHO_HOTSPOT_SELF": str(HELPER), "NIZHO_HOTSPOT_WATCH_EVERY": "0.2", "NIZHO_HOTSPOT_WAIT": "0.5", **extra}
        # What a watcher started through the fake systemd-run runs with: the same folder, never a kill switch.
        watch = {k: v for k, v in e.items() if k not in ("NIZHO_HOTSPOT_DIE_AT", "FAKE_FAIL", "FAKE_NFT_SLEEP", "NIZHO_HOTSPOT_LIMIT",
                                                      "PKEXEC_UID")}  # systemd starts it, not pkexec
        (self.dir / "watch-env").write_text(json.dumps(watch))
        return e

    def helper(self, *args, **extra):
        return subprocess.run([sys.executable, "-I", str(HELPER), *args], env=self.env(**extra),
                              capture_output=True, text=True, timeout=60)

    def blocked(self):
        return self.list.read_text().split() if self.list.exists() else []

    def table(self, name="nizho_hotspot"):
        f = self.dir / f"table-{name}"
        return f.read_text() if f.exists() else ""

    def log(self):
        f = self.dir / "log"
        return f.read_text() if f.exists() else ""

    def assert_nothing_changed(self):
        self.assertFalse(self.list.exists())
        self.assertFalse((self.dir / "nft-log").exists())
        self.assertEqual([c for s in self.sockets for c in s.commands], [])


class Arguments(Base):
    def test_anything_else_is_exit_2_and_changes_nothing(self):
        self.control()
        bad = [[], ["names", "x"], ["block"], ["unblock"], ["apply", A], ["first-only", A], ["block", A, B],
               ["Block", A], ["--help"], ["block", ""], ["block", "02:00:00:00:00:0"], ["block", A + " "],
               ["block", A + "\n"], ["block", "02-00-00-00-00-0a"], ["block", "0200.0000.000a"],
               ["block", "02:00:00:00:00:0a; reboot"], ["block", "$(id)"], ["block", "../../etc/passwd"],
               ["block", "02:00:00:00:00:0g"], ["block", "ff:ff:ff:ff:ff:ff"], ["block", "01:00:5e:00:00:01"],
               ["block", "00:00:00:00:00:00"], ["block", "02:00:00:00:00:0a" * 2], ["block", "٠2:00:00:00:00:0a"],
               ["unblock", "-f"], ["unblock", "0x2:00:00:00:00:0a"], ["block", "02:00:00:00:00:0a\x00"[:17] + "x"],
               ["block", "names"], ["apply", "--", "x"]]
        for args in bad:
            with self.subTest(args=args):
                r = self.helper(*args)
                self.assertEqual(r.returncode, 2, r.stderr)
                self.assertEqual(r.stdout, "")
        self.assert_nothing_changed()
        self.assertEqual(self.log(), "", "no program is run for a wrong call")

    def test_upper_case_address_is_the_same_address(self):
        self.control()
        self.assertEqual(self.helper("block", A.upper()).returncode, 0)
        self.assertEqual(self.blocked(), [A])

    def test_without_the_test_switch_it_refuses_to_run_unprivileged(self):
        env = self.env()
        del env["NIZHO_HOTSPOT_TEST"]
        r = subprocess.run([sys.executable, "-I", str(HELPER), "apply"], env=env, capture_output=True, text=True)
        self.assertEqual(r.returncode, 77)
        self.assertEqual(self.log(), "")

    def test_callers_environment_does_not_reach_the_programs(self):
        (self.dir / "nmcli").write_text("#!/bin/sh\nenv > \"$FAKE_DIR/seen-env\"\nexit 1\n")
        self.helper("names", LD_PRELOAD="/tmp/evil.so", PATH="/tmp/evil", IFS="x", NFT_OPTS="--evil",
                    PYTHONPATH="/tmp/evil", LC_ALL="xx_XX")
        seen = dict(line.split("=", 1) for line in (self.dir / "seen-env").read_text().splitlines() if "=" in line)
        seen.pop("PWD", None), seen.pop("_", None), seen.pop("SHLVL", None), seen.pop("OLDPWD", None)
        self.assertEqual(seen, {"PATH": "/usr/sbin:/usr/bin", "LC_ALL": "C", "FAKE_DIR": str(self.dir)})


class Names(Base):
    def leases(self, text):
        (self.root / "var/lib/NetworkManager/dnsmasq-wlan0.leases").write_bytes(text if isinstance(text, bytes) else text.encode())

    def test_address_ip_and_name(self):
        self.leases(f"1766500000 {A} 10.42.0.23 Pixel-8 01:02:00:00:00:00:0a\n1766500001 {B} 10.42.0.57 * *\n")
        r = self.helper("names")
        self.assertEqual(r.returncode, 0, r.stderr)
        self.assertEqual(r.stdout, f"{A}\t10.42.0.23\tPixel-8\n{B}\t10.42.0.57\t\n")

    def test_hostile_names_are_cleaned(self):
        hostile = [b"\x1b[2J\x1b]0;owned\x07phone", b"<script>alert(1)</script>", b"a\tb", b"$(reboot)", b"`id`;rm",
                   b"x" * 300, b"..%2f..%2fetc", b"\xff\xfe\x00name", "தமிழ்".encode(), b"%s%n%x", b"'\"\\", b"-rf"]
        for raw in hostile:
            with self.subTest(raw=raw):
                self.leases(b"1 " + A.encode() + b" 10.42.0.23 " + raw + b" *\n")
                r = self.helper("names")
                self.assertEqual(r.returncode, 0, r.stderr)
                lines = r.stdout.split("\n")
                self.assertEqual(len(lines), 3, r.stdout)
                mac, ip, name = lines[0].split("\t")
                self.assertEqual((mac, ip), (A, "10.42.0.23"))
                self.assertLessEqual(len(name), 32)
                self.assertRegex(name, r"\A[A-Za-z0-9 _.-]*\Z")

    def test_bad_lease_lines_are_dropped(self):
        self.leases(f"1 {A} 10.42.0.999 a *\n1 {A} 10.42.0.5;x b *\n1 zz:zz 10.42.0.6 c *\ngarbage\n\n"
                    f"1 {B} ::1 d *\n1 {B}\n" + "x" * 5000 + "\n")
        r = self.helper("names")
        self.assertEqual(r.stdout, f"{A}\t-\t\n{B}\t-\t\n")

    def test_lease_file_that_is_a_link_or_huge_is_not_read(self):
        secret = self.dir / "secret"
        secret.write_text(f"1 {A} 10.42.0.23 SECRET *\n")
        (self.root / "var/lib/NetworkManager/dnsmasq-wlan0.leases").symlink_to(secret)
        self.assertEqual(self.helper("names").stdout, f"{A}\t-\t\n{B}\t-\t\n")
        (self.root / "var/lib/NetworkManager/dnsmasq-wlan0.leases").unlink()
        self.leases((f"1 {A} 10.42.0.23 big *\n" * 20000))
        self.assertEqual(self.helper("names").stdout, f"{A}\t-\t\n{B}\t-\t\n")

    def test_only_joined_devices_and_at_most_64(self):
        many = [f"02:00:00:00:01:{i:02x}" for i in range(100)]
        write_stations(self.stations, many)
        self.leases(f"1 02:00:00:00:09:09 10.42.0.9 gone-home *\n")
        out = self.helper("names").stdout.splitlines()
        self.assertEqual(len(out), 64)
        self.assertNotIn("gone-home", "".join(out))

    def test_hostile_station_lines_are_dropped(self):
        write_stations(self.stations, [A], extra="Station 02:00:00:00:00:0c (on wlan9)\nStation $(id) (on wlan0)\n"
                       "Station 02:00:00:00:00:0d (on wlan0) extra\n Station 02:00:00:00:00:0e (on wlan0)\n"
                       "Station ff:ff:ff:ff:ff:ff (on wlan0)\nStation 02:00:00:00:00:0F (on wlan0)\n")
        self.assertEqual(self.helper("names").stdout, f"{A}\t-\t\n")

    def test_no_hotspot(self):
        self.hotspot_off()
        r = self.helper("names")
        self.assertEqual((r.returncode, r.stdout), (3, "not-on\n"))


class FindingTheCard(Base):
    """block is used as the probe: exit 3 means the helper found no hotspot."""

    def refused(self):
        if not self.sockets:
            self.control()
        r = self.helper("block", A)
        self.assertEqual(r.returncode, 3, r.stderr)
        self.assert_nothing_changed()

    def test_ordinary_wifi_is_not_a_hotspot(self):
        self.profile(UUID, mode="infrastructure", method="auto", name="Home")
        self.refused()

    def test_access_point_that_does_not_share(self):
        self.profile(UUID, mode="ap", method="manual", name="x")
        self.refused()

    def test_profile_name_cannot_pose_as_the_settings(self):
        # An ordinary Wi-Fi profile whose NAME carries the lines the helper looks for.
        self.profile(UUID, mode="infrastructure", method="auto\n802-11-wireless.mode:ap\nipv4.method:shared", name="x")
        self.refused()
        self.profile(UUID, mode="ap\nipv4.method:shared", method="auto", name="x")
        self.refused()

    def test_kernel_must_agree_that_the_card_is_an_access_point(self):
        (self.dir / "info-wlan0").write_text("Interface wlan0\n\tssid type AP\n\ttype managed\n")
        self.refused()
        (self.dir / "info-wlan0").write_text("Interface wlan0\n\tssid x\\n\ttype AP \n\ttype managed\n")
        self.refused()

    def test_hostile_card_names(self):
        for name in ("wlan0;reboot", "../../etc", "wlan0 wlan1", "$(id)", '"wlan0', "a" * 16, "", ".", "eth0", "nosuch",
                     "wlan0\\:x", "wlan0}"):
            with self.subTest(name=name):
                (self.dir / "active").write_text(f"{UUID}:802-11-wireless:{name}\n")
                self.refused()

    def test_hostile_uuid_and_type(self):
        for line in (f"{UUID};x:802-11-wireless:wlan0", f"--help:802-11-wireless:wlan0", f"{UUID}:wifi:wlan0",
                     f"{UUID}:802-11-wireless", f"{UUID}:802-11-wireless:wlan0:extra", "AAAAAAAA-2222-3333-4444-555555555555:802-11-wireless:wlan0",
                     "\x00\x01\x02", "x" * 100000):
            with self.subTest(line=line[:40]):
                (self.dir / "active").write_text(line + "\n")
                self.refused()

    def test_nmcli_failing_is_exit_1(self):
        self.control()
        r = self.helper("block", A, FAKE_FAIL="nmcli")
        self.assertEqual(r.returncode, 1)
        self.assert_nothing_changed()


class Block(Base):
    def test_block_saves_drops_and_disconnects(self):
        c = self.control()
        r = self.helper("block", A)
        self.assertEqual(r.returncode, 0, r.stderr)
        self.assertEqual(self.blocked(), [A])
        self.assertEqual(stat.S_IMODE(self.list.stat().st_mode), 0o644)
        self.assertIn(f"elements = {{ {A} }}", self.table())
        self.assertIn('hook ingress devices = { "wlan0" }', self.table())
        self.assertIn("ether saddr @blocked drop", self.table())
        self.assertEqual(c.commands, [f"DENY_ACL ADD_MAC {A}"])
        self.assertEqual(read_stations(self.stations), [B])

    def test_order_is_list_then_traffic_then_deny_list(self):
        self.control()
        seen = {}
        for step in ("before-list", "list-saved", "traffic-stopped", "deny-list-done"):
            for f in (self.list, self.dir / "table-nizho_hotspot"):
                f.unlink(missing_ok=True)
            write_stations(self.stations, [A, B])
            r = self.helper("block", A, NIZHO_HOTSPOT_DIE_AT=step)
            self.assertEqual(r.returncode, -signal.SIGKILL)
            seen[step] = (self.blocked() == [A], A in self.table(), A not in read_stations(self.stations))
        self.assertEqual(seen, {"before-list": (False, False, False), "list-saved": (True, False, False),
                                "traffic-stopped": (True, True, False), "deny-list-done": (True, True, True)})

    def test_still_joined_is_exit_4(self):
        self.control(kicks=False)
        r = self.helper("block", A)
        self.assertEqual(r.returncode, 4, r.stderr)
        self.assertEqual(self.blocked(), [A])
        self.assertIn(A, self.table())

    def test_no_control_socket_is_exit_4_with_traffic_stopped(self):
        r = self.helper("block", A)
        self.assertEqual(r.returncode, 4, r.stderr)
        self.assertIn(A, self.table())

    def test_control_socket_replies_are_not_trusted(self):
        for reply in (b"FAIL\n", b"UNKNOWN COMMAND\n", b"OKAY", b"", b"OK\nFAIL", b"\x00" * 4096, b"<3>OK\n"):
            with self.subTest(reply=reply):
                for s in self.sockets:
                    s.close()
                self.sockets.clear()
                (self.root / "run/wpa_supplicant/wlan0").unlink(missing_ok=True)
                self.control(reply=reply, kicks=True)
                write_stations(self.stations, [A, B])
                self.assertEqual(self.helper("block", A).returncode, 4)

    def test_event_lines_before_the_reply_are_skipped(self):
        self.control(noise=True)
        self.assertEqual(self.helper("block", A).returncode, 0)

    def test_control_socket_that_is_a_file_or_link_is_not_used(self):
        target = self.dir / "elsewhere"
        s = ControlSocket(target, self.stations)
        self.sockets.append(s)
        (self.root / "run/wpa_supplicant/wlan0").symlink_to(target)
        self.assertEqual(self.helper("block", A).returncode, 4)
        self.assertEqual(s.commands, [])

    def test_only_a_device_joined_now(self):
        self.control()
        r = self.helper("block", "02:00:00:00:00:99")
        self.assertEqual(r.returncode, 3)
        self.assert_nothing_changed()

    def test_no_hotspot(self):
        self.hotspot_off()
        self.assertEqual(self.helper("block", A).returncode, 3)
        self.assert_nothing_changed()

    def test_full_list(self):
        full = [f"02:00:00:00:02:{i:02x}" for i in range(64)]
        self.list.write_text("".join(m + "\n" for m in full))
        self.control()
        r = self.helper("block", A)
        self.assertEqual(r.returncode, 3, r.stderr)
        self.assertEqual(self.blocked(), full)
        self.assertFalse((self.dir / "nft-log").exists())
        # Blocking one that is already on the full list still works (it is not a 65th).
        write_stations(self.stations, [full[3], B])
        self.assertEqual(self.helper("block", full[3]).returncode, 0)
        self.assertEqual(self.blocked(), full)

    def test_blocking_twice_keeps_one_entry(self):
        self.control()
        self.helper("block", A)
        write_stations(self.stations, [A, B])
        self.assertEqual(self.helper("block", A).returncode, 0)
        self.assertEqual(self.blocked(), [A])

    def test_traffic_rule_failing_is_exit_1_and_apply_repairs(self):
        c = self.control()
        r = self.helper("block", A, FAKE_FAIL="nft-load")
        self.assertEqual(r.returncode, 1)
        self.assertEqual(self.blocked(), [A])
        self.assertEqual(c.commands, [], "the deny list is not touched when the traffic rule failed")
        self.assertEqual(self.helper("apply").returncode, 0)
        self.assertIn(A, self.table())
        self.assertEqual(c.denied, {A})

    def test_list_that_is_a_link_is_not_followed(self):
        victim = self.dir / "victim"
        victim.write_text("keep me\n")
        self.list.symlink_to(victim)
        self.control()
        r = self.helper("block", A)
        self.assertEqual(r.returncode, 1, r.stderr)
        self.assertEqual(victim.read_text(), "keep me\n")

    def test_started_with_output_closed(self):
        self.control()
        r = subprocess.run([sys.executable, "-I", str(HELPER), "block", A], env=self.env(),
                           preexec_fn=lambda: (os.close(0), os.close(1), os.close(2)), timeout=60)
        self.assertEqual(r.returncode, 0)
        self.assertEqual(self.list.read_text(), f"{A}\n", "a message never lands in the list")
        self.assertEqual((self.root / "run/nizho-hotspot-devices/lock").read_text(), "")

    def test_nothing_from_the_address_reaches_a_shell(self):
        self.control()
        self.helper("block", A)
        for line in self.log().splitlines():
            self.assertNotIn(A, line, "the address goes to nft on standard input, never as an argument")


class Unblock(Base):
    def setUp(self):
        super().setUp()
        self.c = self.control()
        self.assertEqual(self.helper("block", A).returncode, 0)
        self.assertEqual(self.helper("block", B).returncode, 0)

    def test_unblock_reverses_all_three(self):
        r = self.helper("unblock", A)
        self.assertEqual(r.returncode, 0, r.stderr)
        self.assertEqual(self.blocked(), [B])
        self.assertNotIn(A, self.table())
        self.assertIn(B, self.table())
        self.assertEqual(self.c.denied, {B})

    def test_last_one_removes_the_table(self):
        self.helper("unblock", A)
        self.assertEqual(self.helper("unblock", B).returncode, 0)
        self.assertEqual(self.blocked(), [])
        self.assertEqual(self.table(), "")

    def test_only_an_address_on_the_list(self):
        before = (self.blocked(), self.table(), list(self.c.commands))
        r = self.helper("unblock", "02:00:00:00:00:99")
        self.assertEqual(r.returncode, 3)
        self.assertEqual((self.blocked(), self.table(), self.c.commands), before)

    def test_works_with_the_hotspot_off(self):
        self.hotspot_off()
        self.assertEqual(self.helper("unblock", A).returncode, 0)
        self.assertEqual(self.blocked(), [B])

    def test_killed_after_the_list_leaves_it_stopped_until_apply(self):
        r = self.helper("unblock", A, NIZHO_HOTSPOT_DIE_AT="list-saved")
        self.assertEqual(r.returncode, -signal.SIGKILL)
        self.assertEqual(self.blocked(), [B])
        self.assertIn(A, self.table(), "still stopped: the safe side")
        self.assertEqual(self.helper("apply").returncode, 0)
        self.assertNotIn(A, self.table())

    def test_layer_that_cannot_be_undone(self):
        r = self.helper("unblock", A, FAKE_FAIL="nft-load")
        self.assertEqual(r.returncode, 1)
        self.assertEqual(self.blocked(), [B])
        self.assertEqual(self.c.denied, {A, B}, "the deny list is not opened while the traffic rule could not be loaded")
        self.c.close()
        (self.root / "run/wpa_supplicant/wlan0").unlink()
        self.assertEqual(self.helper("unblock", B).returncode, 4)
        self.assertEqual(self.blocked(), [])
        self.assertEqual(self.table(), "")


class Apply(Base):
    def test_loads_the_list_on_the_hotspot_card(self):
        self.list.write_text(f"{A}\n{B}\n")
        c = self.control(kicks=False)
        r = self.helper("apply")
        self.assertEqual(r.returncode, 0, r.stderr)
        self.assertIn(f"elements = {{ {A}, {B} }}", self.table())
        self.assertIn('devices = { "wlan0" }', self.table())
        self.assertEqual(c.denied, {A, B})

    def test_empty_list_removes_the_table(self):
        self.control()
        self.helper("block", A)
        self.helper("unblock", A)
        self.assertEqual(self.helper("apply").returncode, 0)
        self.assertEqual(self.table(), "")

    def test_no_list_file(self):
        self.assertEqual(self.helper("apply").returncode, 0)
        self.assertEqual(self.table(), "")

    def test_failing_with_a_non_empty_list_is_exit_1(self):
        self.list.write_text(f"{A}\n")
        self.assertEqual(self.helper("apply", FAKE_FAIL="nft-load").returncode, 1)
        self.list.write_text("")
        self.assertEqual(self.helper("apply", FAKE_FAIL="nft-load").returncode, 0)

    def test_deny_list_out_of_reach_is_exit_4(self):
        self.list.write_text(f"{A}\n")
        self.assertEqual(self.helper("apply").returncode, 4)
        self.assertIn(A, self.table())

    def test_hostile_list_file(self):
        self.list.write_bytes(f"{A}\n{A}\n; flush ruleset\n{A.upper()}\n 02:00:00:00:00:0c\n02:00:00:00:00:0d }} }}\n"
                              f"\xff\xfe\nff:ff:ff:ff:ff:ff\n{B}\n".encode("latin-1"))
        self.control(kicks=False)
        r = self.helper("apply")
        self.assertEqual(r.returncode, 0, r.stderr)
        self.assertEqual(self.blocked(), [A, B], "the file is rewritten with addresses only")
        self.assertIn(f"elements = {{ {A}, {B} }}", self.table())
        self.assertNotIn("flush", (self.dir / "nft-log").read_text())

    def test_more_than_64_lines_keeps_64(self):
        self.list.write_text("".join(f"02:00:00:00:03:{i:02x}\n" for i in range(200)))
        self.control(kicks=False)
        self.assertEqual(self.helper("apply").returncode, 0)
        self.assertEqual(len(self.blocked()), 64)

    def test_huge_list_file_is_exit_1(self):
        self.list.write_text(f"{A}\n" * 20000)
        self.assertEqual(self.helper("apply").returncode, 1)
        self.assertFalse((self.dir / "nft-log").exists())


class Kills(Base):
    """A kill at any step leaves the old or the new list, and the next apply makes the rest agree."""

    def test_every_step_of_block_then_apply(self):
        c = self.control()
        for step in ("locked", "before-list", "list-temp-written", "list-saved", "traffic-stopped", "deny-list-done"):
            with self.subTest(step=step):
                for f in (self.list, self.dir / "table-nizho_hotspot"):
                    f.unlink(missing_ok=True)
                c.denied.clear()
                write_stations(self.stations, [A, B])
                r = self.helper("block", A, NIZHO_HOTSPOT_DIE_AT=step)
                self.assertEqual(r.returncode, -signal.SIGKILL)
                self.assertIn(self.blocked(), ([], [A]), "old list or new list, never half")
                if self.list.exists():
                    self.assertEqual(self.list.read_text(), f"{A}\n")
                self.assertEqual(self.helper("apply").returncode, 0, "the lock was released by the kill")
                want = self.blocked() == [A]
                self.assertEqual(A in self.table(), want)
                self.assertEqual(A in c.denied, want)
                leftovers = [f.name for f in self.list.parent.iterdir() if f.name.startswith(".hotspot-blocked.")]
                if step != "list-temp-written":
                    self.assertEqual(leftovers, [])

    def test_temporary_file_from_a_kill_is_removed_by_the_next_change(self):
        self.control()
        self.helper("block", A, NIZHO_HOTSPOT_DIE_AT="list-temp-written")
        self.assertEqual(len(list(self.list.parent.iterdir())), 1)
        self.assertEqual(self.helper("block", B).returncode, 0)
        self.assertEqual([f.name for f in self.list.parent.iterdir()], ["hotspot-blocked"])
        self.assertEqual(self.blocked(), [B])

    def test_real_kill_while_nft_runs(self):
        c = self.control()
        p = subprocess.Popen([sys.executable, "-I", str(HELPER), "block", A], env=self.env(FAKE_NFT_SLEEP="30"),
                             stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
        end = time.time() + 20
        while not (self.dir / "nft-started").exists() and time.time() < end:
            time.sleep(0.05)
        self.assertTrue((self.dir / "nft-started").exists())
        p.kill()
        p.wait()
        self.stop_fake_nft()  # the fake nft this test started
        self.assertEqual(self.blocked(), [A])
        self.assertEqual(self.table(), "")
        self.assertEqual(self.helper("apply").returncode, 0)
        self.assertIn(A, self.table())
        self.assertEqual(c.denied, {A})

    def test_two_at_once_do_not_lose_an_entry(self):
        self.control()
        procs = [subprocess.Popen([sys.executable, "-I", str(HELPER), "block", m], env=self.env(FAKE_NFT_SLEEP="0.4"),
                                  stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL) for m in (A, B)]
        for p in procs:
            p.wait(timeout=60)
        self.assertEqual(sorted(self.blocked()), [A, B])
        self.assertIn(A, self.table())
        self.assertIn(B, self.table())


class FirstOnly(Base):
    def test_only_on_the_phone_transfer_profile(self):
        c = self.control()
        r = self.helper("first-only")
        self.assertEqual(r.returncode, 3, r.stderr)
        self.assertEqual(self.table("nizho_hotspot_first"), "")
        self.assertEqual(c.commands, [])

    def test_name_with_extra_lines_is_not_the_profile(self):
        self.control()
        self.hotspot_on(name="x\nconnection.id:Phone Transfer")
        self.assertEqual(self.helper("first-only").returncode, 3)
        self.hotspot_on(name="Phone Transfer\n")
        self.assertEqual(self.helper("first-only").returncode, 3)

    def test_keeps_the_device_that_joined_first(self):
        c = self.control()
        self.hotspot_on(name="Phone Transfer")
        r = self.helper("first-only")
        self.assertEqual(r.returncode, 0, r.stderr)
        self.assertIn(f"ether saddr != {A} drop", self.table("nizho_hotspot_first"))
        self.assertEqual(c.accepted, {A})
        self.assertEqual(self.blocked(), [], "the block list is not touched")

    def test_nobody_joined(self):
        self.hotspot_on(name="Phone Transfer")
        write_stations(self.stations, [])
        self.assertEqual(self.helper("first-only").returncode, 3)

    def test_rule_goes_when_the_transfer_hotspot_has_gone(self):
        self.control()
        self.hotspot_on(name="Phone Transfer")
        self.helper("first-only")
        self.assertEqual(self.helper("apply").returncode, 0)
        self.assertNotEqual(self.table("nizho_hotspot_first"), "", "kept while that hotspot is on")
        self.hotspot_off()
        self.assertEqual(self.helper("apply").returncode, 0)
        self.assertEqual(self.table("nizho_hotspot_first"), "")


class GuardianFixes(Base):
    """One test for each point of the review of 23 December (M1, M3, M4, M5 and the cheap lower ones)."""

    # M1: the drop rules live only as long as the hotspot does.
    def test_m1_no_rules_without_a_hotspot(self):
        self.list.write_text(f"{A}\n")
        self.hotspot_off()
        self.assertEqual(self.helper("apply").returncode, 0)
        self.assertEqual(self.table(), "", "no rule on a card that runs no hotspot, for no length of time")
        self.assertEqual(self.helper("apply").returncode, 0)
        self.assertEqual(self.table(), "")

    def test_m1_rules_go_when_the_hotspot_ends_without_anybody_calling(self):
        self.control()
        self.assertEqual(self.helper("block", A).returncode, 0)
        self.assertIn(A, self.table())
        self.hotspot_off()  # crash, NetworkManager restart, turned off elsewhere: nobody runs apply
        self.assertTrue(self.wait_for(lambda: self.table() == ""), "the watcher removes the rules by itself")
        self.assertTrue(self.wait_for(lambda: not self.watchers()), "and then leaves")

    def test_m1_card_that_went_back_to_ordinary_wifi(self):
        self.control()
        self.helper("block", A)
        (self.dir / "info-wlan0").write_text("Interface wlan0\n\ttype managed\n")
        self.assertTrue(self.wait_for(lambda: self.table() == ""))

    def test_m1_rules_expire_by_themselves_and_only_the_hotspot_card_is_named(self):
        self.control()
        self.helper("block", A)
        self.assertIn("flags timeout", self.table())
        self.assertIn("timeout 60s", self.table(), "a rule nobody renews is gone after a minute")
        self.assertIn('devices = { "wlan0" }', self.table())
        self.assertNotIn("wlan1", self.table())

    def test_m1_first_only_goes_with_the_hotspot_and_cannot_outlive_it(self):
        self.control()
        self.hotspot_on(name="Phone Transfer")
        self.assertEqual(self.helper("first-only").returncode, 0)
        rule = self.table("nizho_hotspot_first")
        self.assertIn(f"iifname @live ether saddr != {A} drop", rule, "the rule needs a live entry to match at all")
        self.assertIn("timeout 60s", rule)
        self.hotspot_off()
        self.assertTrue(self.wait_for(lambda: self.table("nizho_hotspot_first") == ""))

    def test_m1_watcher_that_cannot_start_is_a_failure_not_a_quiet_expiry(self):
        self.control()
        r = self.helper("block", A, FAKE_FAIL="systemd-run")
        self.assertEqual(r.returncode, 1, r.stderr)
        self.list.write_text(f"{A}\n")
        self.assertEqual(self.helper("apply", FAKE_FAIL="systemd-run").returncode, 1)

    def test_m1_one_watcher_only(self):
        self.control()
        self.helper("block", A)
        self.helper("block", B)
        self.helper("apply")
        self.assertEqual(len(self.watchers()), 1)
        r = self.helper("watch")  # a second one, started by hand, leaves at once
        self.assertEqual(r.returncode, 0)

    def test_m1_address_of_this_computers_own_network_is_refused(self):
        (self.root / "proc/net/arp").write_text(
            "IP address       HW type     Flags       HW address            Mask     Device\n"
            f"192.168.1.1      0x1         0x2         {A}     *        eth0\n"
            f"10.42.0.23       0x1         0x2         {B}     *        wlan0\n")
        self.control()
        r = self.helper("block", A)
        self.assertEqual(r.returncode, 3, r.stderr)
        self.assert_nothing_changed()
        self.assertEqual(self.helper("block", B).returncode, 0, "a neighbour on the hotspot's own card can be blocked")

    # M3: a failing iw or nmcli is a failure.
    def test_m3_iw_failing_is_not_no_hotspot(self):
        self.list.write_text(f"{A}\n")
        r = self.helper("apply", FAKE_FAIL="iw")
        self.assertEqual(r.returncode, 1, r.stderr)
        self.assertEqual(self.table(), "")

    def test_m3_unblock_with_nmcli_failing_leaves_the_other_blocks_alone(self):
        self.control()
        self.helper("block", A)
        self.helper("block", B)
        self.stop_watchers()
        before = self.table()
        r = self.helper("unblock", A, FAKE_FAIL="nmcli")
        self.assertEqual(r.returncode, 4, r.stderr)
        self.assertEqual(self.blocked(), [B])
        self.assertEqual(self.table(), before, "the rules are not replaced when the hotspot cannot be seen")
        self.assertIn("could not be checked", r.stderr)

    def test_m3_blocks_are_renewed_while_the_hotspot_is_on(self):
        self.control()
        self.helper("block", A)
        loads = lambda: (self.dir / "nft-log").read_text().count(f"elements = {{ {A} }}")
        first = loads()
        self.assertTrue(self.wait_for(lambda: loads() >= first + 3), "the watcher loads the list again and again")

    # H3: a renewal that fails is not passed over in silence.
    def held(self):
        """Seconds the note still gives the loaded rules; None without a note."""
        f = self.root / "run/nizho-hotspot-held"
        if not f.exists():
            return None
        self.assertEqual(stat.S_IMODE(f.stat().st_mode), 0o644, "the service of the signed-in person reads it")
        self.assertRegex(f.read_text(), r"\A[0-9]+\n\Z")
        return int(f.read_text()) - time.clock_gettime(time.CLOCK_BOOTTIME)

    def test_h3_the_note_says_how_long_the_rules_live(self):
        self.control()
        self.assertIsNone(self.held())
        self.assertEqual(self.helper("block", A).returncode, 0)
        self.assertTrue(50 < self.held() <= 55, self.held())
        self.helper("unblock", A)
        self.assertIsNone(self.held(), "nothing is stopped any more")
        self.helper("block", B)
        self.hotspot_off()
        self.assertTrue(self.wait_for(lambda: self.held() is None), "the hotspot has gone")

    def test_h3_a_block_whose_rule_failed_leaves_no_note(self):
        self.control()
        self.assertEqual(self.helper("block", A, FAKE_FAIL="nft-load").returncode, 1)
        self.assertIsNone(self.held())

    def test_h3_renewals_that_fail_run_out_and_are_tried_again(self):
        self.control()
        self.assertEqual(self.helper("block", A, NIZHO_HOTSPOT_RULE_SECONDS="8").returncode, 0)
        time.sleep(3.5)
        self.assertGreater(self.held(), 0, "renewed again and again")
        (self.dir / "nft-fails").touch()
        self.assertTrue(self.wait_for(lambda: self.held() <= 0, 6), "nobody may call its traffic stopped any more")
        self.assertEqual(len(self.watchers()), 1, "the watcher stays")
        (self.dir / "nft-fails").unlink()
        self.assertTrue(self.wait_for(lambda: self.held() > 0), "loaded again")

    def test_h3_a_failed_renewal_is_tried_again_before_the_next_round(self):
        self.control()
        self.assertEqual(self.helper("block", A, NIZHO_HOTSPOT_WATCH_EVERY="2000").returncode, 0)
        self.stop_watchers()
        (self.dir / "nft-fails").touch()
        loads = lambda: (self.dir / "nft-log").read_text().count(f"elements = {{ {A} }}")
        before = loads()
        watcher = subprocess.Popen([sys.executable, "-I", str(HELPER), "watch"], env=self.env(NIZHO_HOTSPOT_WATCH_EVERY="2000"),
                                   stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
        try:
            self.assertTrue(self.wait_for(lambda: loads() >= before + 2, 8), "tried again within seconds")
        finally:
            watcher.kill()
            watcher.wait()

    # M4: nobody can hold the lock through an unread pipe, and the helper ends by itself.
    def full_pipe(self):
        r, w = os.pipe()
        os.set_blocking(w, False)
        try:
            while True:
                os.write(w, b"x" * 65536)
        except BlockingIOError:
            pass
        os.set_blocking(w, True)
        return r, w

    def test_m4_names_into_an_unread_pipe_does_not_hold_the_lock(self):
        self.control()
        r, w = self.full_pipe()
        stuck = subprocess.Popen([sys.executable, "-I", str(HELPER), "names"], env=self.env(), stdout=w, stderr=subprocess.DEVNULL)
        try:
            time.sleep(1.0)
            started = time.time()
            self.assertEqual(self.helper("block", A).returncode, 0)
            self.assertEqual(self.helper("unblock", A).returncode, 0)
            self.assertLess(time.time() - started, 5)
        finally:
            stuck.kill(), stuck.wait(), os.close(r), os.close(w)

    def test_m4_message_into_an_unread_pipe_does_not_hold_the_lock(self):
        r, w = self.full_pipe()  # no control socket: block ends with a message and exit 4
        stuck = subprocess.Popen([sys.executable, "-I", str(HELPER), "block", A], env=self.env(), stdout=subprocess.DEVNULL, stderr=w)
        try:
            self.assertTrue(self.wait_for(lambda: self.blocked() == [A]))
            time.sleep(1.5)
            started = time.time()
            self.assertEqual(self.helper("apply").returncode, 4)
            self.assertLess(time.time() - started, 5)
        finally:
            stuck.kill(), stuck.wait(), os.close(r), os.close(w)

    def test_m4_the_helper_ends_itself_at_its_time_limit(self):
        self.control()
        started = time.time()
        r = self.helper("block", A, FAKE_NFT_SLEEP="30", NIZHO_HOTSPOT_LIMIT="1")
        self.assertEqual(r.returncode, -signal.SIGALRM)
        self.assertLess(time.time() - started, 4)
        self.stop_fake_nft()  # the fake nft this test started
        self.assertEqual(self.helper("apply").returncode, 0, "the lock went with it")
        self.assertIn("signal.alarm(", HELPER.read_text())

    # M5: only a device that passed the password counts as joined.
    def test_m5_not_authorized_is_not_joined(self):
        self.control()
        write_stations(self.stations, [A, B], not_authorized=(A,))
        self.assertEqual(self.helper("names").stdout, f"{B}\t-\t\n")
        self.assertEqual(self.helper("block", A).returncode, 3)
        self.assert_nothing_changed()
        self.hotspot_on(name="Phone Transfer")
        self.assertEqual(self.helper("first-only").returncode, 0)
        self.assertIn(f"!= {B} drop", self.table("nizho_hotspot_first"), "the device kept is the first that passed the password")

    def test_m5_station_without_an_authorized_line_is_not_joined(self):
        (self.stations).write_text(f"Station {A} (on wlan0)\n\tconnected time:\t60 seconds\n")
        self.assertEqual(self.helper("names").stdout, "")

    # L3, L6
    def test_l3_first_only_mode_is_set_again_after_a_block(self):
        c = self.control()
        self.hotspot_on(name="Phone Transfer")
        write_stations(self.stations, [A, B, "02:00:00:00:00:0c"])
        self.helper("first-only")
        self.assertIn(f"DEAUTHENTICATE {B}", c.commands, "devices that had joined before are disconnected")
        self.assertEqual(self.helper("block", B).returncode, 0)
        self.assertEqual(c.commands[-1], f"ACCEPT_ACL ADD_MAC {A}", "the deny command switched the mode; accept is sent last")

    def test_l6_more_than_64_says_so(self):
        write_stations(self.stations, [f"02:00:00:00:01:{i:02x}" for i in range(70)])
        r = self.helper("names")
        self.assertEqual(len(r.stdout.splitlines()), 64)
        self.assertIn("more devices are joined than the 64 shown", r.stderr)


class SecondReview(Base):
    """The points of the re-check of 23 December (W1 to W6)."""

    def test_w1_watch_through_pkexec_is_refused(self):
        self.hotspot_off()
        r = self.helper("watch", PKEXEC_UID="1000")
        self.assertEqual(r.returncode, 2, r.stderr)
        self.assertEqual(self.log(), "")
        self.assertFalse((self.root / "run/nizho-hotspot-devices/watch.lock").exists(), "its lock is not even touched")
        # The other calls are what pkexec is for.
        self.hotspot_on()
        self.control()
        self.assertEqual(self.helper("block", A, PKEXEC_UID="1000").returncode, 0)

    def test_w1b_a_change_cannot_be_stopped_from_the_terminal(self):
        self.control()
        p = subprocess.Popen([sys.executable, "-I", str(HELPER), "block", A], env=self.env(FAKE_NFT_SLEEP="2"),
                             stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
        try:
            self.assertTrue(self.wait_for(lambda: (self.dir / "nft-started").exists(), 20))
            for sig in (signal.SIGTSTP, signal.SIGTTIN, signal.SIGTTOU):
                os.kill(p.pid, sig)
            self.assertEqual(p.wait(timeout=15), 0, "it went on and released the lock")
        finally:
            p.kill(), p.wait()
        self.assertEqual(self.blocked(), [A])

    def test_w2_watcher_survives_a_change_lock_held_for_long(self):
        self.control()
        self.helper("block", A)
        loads = lambda: (self.dir / "nft-log").read_text().count(f"elements = {{ {A} }}")
        fd = os.open(self.root / "run/nizho-hotspot-devices/lock", os.O_RDWR)
        import fcntl
        fcntl.flock(fd, fcntl.LOCK_EX)
        time.sleep(11.5)  # longer than the 10 s a call waits for the lock
        os.close(fd)
        self.assertEqual(len(self.watchers()), 1, "the watcher is still there")
        before = loads()
        self.assertTrue(self.wait_for(lambda: loads() >= before + 2, 8), "and renews again")

    def test_w3_unblock_makes_sure_the_remaining_blocks_are_kept(self):
        self.control()
        self.helper("block", A)
        self.helper("block", B)
        self.stop_watchers()
        self.assertEqual(self.helper("unblock", A).returncode, 0)
        self.assertEqual(len(self.watchers()), 1, "a watcher renews the block that is left")
        self.stop_watchers()
        write_stations(self.stations, [A, B])
        self.assertEqual(self.helper("block", A, FAKE_FAIL="systemd-run").returncode, 1)
        self.assertEqual(self.blocked(), [B, A])
        r = self.helper("unblock", A, FAKE_FAIL="systemd-run")
        self.assertEqual(r.returncode, 1, "and says so when it cannot")
        self.stop_watchers()
        self.assertEqual(self.helper("unblock", B).returncode, 0, "nothing left to keep: no watcher needed")
        self.assertEqual(self.watchers(), [])

    def test_w4_unblock_during_first_only_sets_accept_only_again(self):
        c = self.control()
        self.hotspot_on(name="Phone Transfer")
        write_stations(self.stations, [A, B])
        self.helper("first-only")
        self.helper("block", B)
        self.assertEqual(self.helper("unblock", B).returncode, 0)
        self.assertEqual(c.commands[-2:], [f"DENY_ACL DEL_MAC {B}", f"ACCEPT_ACL ADD_MAC {A}"])

    def test_w5_the_device_is_disconnected_even_when_no_watcher_can_start(self):
        c = self.control()
        r = self.helper("block", A, FAKE_FAIL="systemd-run")
        self.assertEqual(r.returncode, 1)
        self.assertEqual(c.commands, [f"DENY_ACL ADD_MAC {A}"])
        self.assertIn("lapse", r.stderr)

    def test_w6_a_look_at_the_watcher_lock_does_not_send_a_starting_watcher_away(self):
        import fcntl
        self.assertEqual(self.helper("apply").returncode, 0)  # makes the folder
        self.list.write_text(f"{A}\n")
        fd = os.open(self.root / "run/nizho-hotspot-devices/watch.lock", os.O_RDWR | os.O_CREAT, 0o600)
        fcntl.flock(fd, fcntl.LOCK_SH)  # another call is looking, for an instant
        p = subprocess.Popen([sys.executable, "-I", str(HELPER), "watch"], env=self.env(), stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
        try:
            time.sleep(0.4)
            os.close(fd)
            time.sleep(1.0)
            self.assertIsNone(p.poll(), "the watcher waited a moment and stayed")
        finally:
            p.kill(), p.wait()

    def test_texts(self):
        helper, policy = HELPER.read_text(), POLICY.read_text()
        self.assertNotIn("from the dispatcher", helper)
        self.assertNotIn("never lapses without a word", helper)
        self.assertIn("unless it is\nstopped from outside", helper)
        self.assertIn("block their addresses", policy)
        self.assertNotIn("block hotspot devices", policy)


class ThirdReview(Base):
    """N1 and N2 of the second re-check of 23 December."""

    def test_n1_reply_socket_is_in_wpa_supplicants_own_folder(self):
        c = self.control()
        self.assertEqual(self.helper("block", A).returncode, 0)
        self.assertEqual([str(Path(x).parent) for x in c.senders], [str(self.root / "run/wpa_supplicant")],
                         "the folder wpa_supplicant may write to; it is closed to normal users")
        left = sorted(f.name for f in (self.root / "run/wpa_supplicant").iterdir())
        self.assertEqual(left, ["wlan0"], "and nothing of ours stays there")
        self.assertGreater(len(Path(c.senders[0]).name), 15, "longer than any card name, so it can never be a card's socket")

    def test_n1_one_missing_reply_and_the_card_is_not_asked_again(self):
        c = self.control(reply=None)
        many = [f"02:00:00:00:04:{i:02x}" for i in range(12)]
        self.list.write_text("".join(m + "\n" for m in many))
        started = time.time()
        r = self.helper("apply")
        took = time.time() - started
        self.assertEqual(r.returncode, 4, r.stderr)
        self.assertLess(took, 10, "twelve blocked addresses must not run into the 30 second limit")
        self.assertEqual(len(c.commands), 1)
        for m in many:
            self.assertIn(m, self.table(), "the traffic rules are loaded all the same")
        self.assertEqual(len(self.watchers()), 1)

    def test_n1_block_with_a_silent_socket_is_exit_4_quickly(self):
        c = self.control(reply=None)
        self.hotspot_on(name="Phone Transfer")
        write_stations(self.stations, [A, B])
        self.helper("first-only")
        started = time.time()
        self.assertEqual(self.helper("block", B).returncode, 4)
        self.assertLess(time.time() - started, 6)
        self.assertEqual(len(c.commands), 2, "one for first-only, one for block; nothing more to a card that does not answer")

    def test_n1_an_answer_that_says_no_does_not_silence_the_card(self):
        c = self.control(reply=b"FAIL\n")
        self.list.write_text(f"{A}\n{B}\n")
        self.assertEqual(self.helper("apply").returncode, 4)
        self.assertEqual(len(c.commands), 2, "FAIL is an answer: the next address is still tried")

    def test_n2_a_watcher_that_dies_is_started_again_by_systemd(self):
        self.control()
        self.helper("block", A)
        line = [l for l in self.log().splitlines() if l.startswith("systemd-run ")][0]
        self.assertIn("--property=Restart=on-failure", line)
        self.assertIn("--property=RestartSec=2", line)
        self.assertTrue(line.endswith(f"{HELPER} watch"))

    def test_dispatcher_only_asks_for_the_unit(self):
        script = (REPO / "system/NetworkManager/50-nizho-hotspot").read_text()
        code = [l for l in script.splitlines() if l and not l.startswith("#")]
        self.assertEqual(code[-1], "exec /usr/bin/systemctl --no-block restart nizho-hotspot-rules.service",
                         "the helper is not run from the script: other connections would wait for it")
        self.assertFalse([l for l in code if "nizho-hotspot-devices" in l])
        containerfile = (REPO / "Containerfile").read_text()
        for line in ("COPY system/NetworkManager/50-nizho-hotspot /usr/lib/NetworkManager/dispatcher.d/no-wait.d/50-nizho-hotspot",
                     "COPY system/systemd/nizho-hotspot-rules.service /usr/lib/systemd/system/nizho-hotspot-rules.service",
                     "ln -s no-wait.d/50-nizho-hotspot /usr/lib/NetworkManager/dispatcher.d/50-nizho-hotspot"):
            self.assertIn(line, containerfile)

    def test_unit_runs_the_helper_where_wpa_supplicant_may_answer_it(self):
        unit = (REPO / "system/systemd/nizho-hotspot-rules.service").read_text()
        lines = [l for l in unit.splitlines() if l and not l.startswith("#")]
        self.assertEqual(lines, [
            "[Unit]", "Description=Nizho hotspot rules for blocked devices", "StartLimitIntervalSec=0",
            "[Service]", "Type=oneshot", "SELinuxContext=-system_u:system_r:unconfined_t:s0",
            "ExecStart=/usr/libexec/nizho-hotspot-devices apply", "SuccessExitStatus=4", "TimeoutStartSec=40"],
            "no [Install] (never at boot), and nothing that hides a failure")

    def test_nothing_here_weakens_selinux(self):
        for name in ("Containerfile", "system/nizho-hotspot-devices", "system/systemd/nizho-hotspot-rules.service",
                     "system/NetworkManager/50-nizho-hotspot"):
            code = "\n".join(l for l in (REPO / name).read_text().splitlines() if not l.lstrip().startswith("#"))
            for word in ("setenforce", "semodule", "semanage permissive", "audit2allow", "SELINUX=permissive", "SELINUX=disabled"):
                self.assertNotIn(word, code, name)

    def test_apply_stopped_at_any_point_is_repaired_by_the_next_one(self):
        """The unit is restarted by each event, so a running apply may be ended in the middle."""
        for step in ("locked", "before-rules", "traffic-stopped"):
            with self.subTest(step=step):
                self.list.write_text(f"{A}\n")
                r = self.helper("apply", NIZHO_HOTSPOT_DIE_AT=step)
                self.assertEqual(r.returncode, -signal.SIGKILL)
                self.assertEqual(self.blocked(), [A], "the list is never touched")
                c = self.control()
                self.assertEqual(self.helper("apply").returncode, 0)
                self.assertIn(A, self.table())
                self.assertEqual(c.denied, {A})
                c.close()
                self.sockets.remove(c)
                c.path.unlink()


class ReasonWords(Base):
    """org.nizho.Hotspot tells a refusal's reason by one word on standard output, not by the sentence."""

    def word(self, *args, **extra):
        r = self.helper(*args, **extra)
        self.assertEqual(r.returncode, 3, r.stderr)
        self.assertIn("nothing was changed", r.stderr)
        return r.stdout

    def test_each_refusal_has_its_word(self):
        self.control()
        self.assertEqual(self.word("block", "02:00:00:00:00:99"), "not-joined\n")
        self.assertEqual(self.word("unblock", A), "not-on-list\n")
        (self.root / "proc/net/arp").write_text(
            "IP address       HW type     Flags       HW address            Mask     Device\n"
            f"192.168.1.1      0x1         0x2         {B}     *        eth0\n")
        self.assertEqual(self.word("block", B), "own-network\n")
        self.list.write_text("".join(f"02:00:00:00:02:{i:02x}\n" for i in range(64)))
        self.assertEqual(self.word("block", A), "list-full\n")
        self.hotspot_off()
        self.assertEqual(self.word("block", A), "not-on\n")
        self.assertEqual(self.word("names"), "not-on\n")

    def test_no_word_for_anything_else(self):
        self.control()
        self.assertEqual(self.helper("block", A).stdout, "")
        self.assertEqual(self.helper("unblock", A).stdout, "")
        self.assertEqual(self.helper("block", B, FAKE_FAIL="nmcli").stdout, "")
        self.assertEqual(self.helper("block", "nonsense").stdout, "")


class Policy(unittest.TestCase):
    def test_signed_in_user_without_password_everyone_else_refused(self):
        action = ET.parse(POLICY).getroot().find("action")
        self.assertEqual(action.get("id"), "org.nizho.hotspot-devices")
        d = action.find("defaults")
        self.assertEqual((d.findtext("allow_any"), d.findtext("allow_inactive"), d.findtext("allow_active")),
                         ("no", "no", "yes"))
        annotations = {a.get("key"): a.text for a in action.findall("annotate")}
        self.assertEqual(annotations, {"org.freedesktop.policykit.exec.path": "/usr/libexec/nizho-hotspot-devices"})

    def test_texts_claim_only_what_blocking_does(self):
        text = (POLICY.read_text() + HELPER.read_text()).lower()
        for word in ("permanent", "banned", "secure", "private", "can't use the hotspot"):
            self.assertNotIn(word, text)

    def test_dispatcher_passes_nothing_on(self):
        script = (REPO / "system/NetworkManager/50-nizho-hotspot").read_text()
        self.assertEqual(subprocess.run(["sh", str(REPO / "system/NetworkManager/50-nizho-hotspot"), "wlan0", "dhcp4-change"]).returncode, 0)
        self.assertEqual(subprocess.run(["sh", str(REPO / "system/NetworkManager/50-nizho-hotspot"), "no such card", "up"]).returncode, 0)

    def test_programs_are_fixed_absolute_paths_and_no_shell(self):
        text = HELPER.read_text()
        for line in ('NMCLI = "/usr/bin/nmcli"', 'IW = "/usr/sbin/iw"', 'NFT = "/usr/sbin/nft"'):
            self.assertIn(line, text)
        for word in ("shell=True", "os.system", "os.popen", "eval(", "exec("):
            self.assertNotIn(word, text)


# --- the real nft, inside a network namespace of its own ---------------------------------------

INSIDE = r'''
set -eu
d=$1; helper=$2; py=$3
ip link set lo up
unshare -n sleep 120 &
peer=$!
trap 'kill $peer 2>/dev/null' EXIT
sleep 0.3
ip link add hs0 address 02:00:00:00:10:01 type veth peer name hs1 address 02:00:00:00:00:0a netns $peer
ip addr add 10.99.0.1/24 dev hs0
ip link set hs0 up
in_peer() { nsenter -t $peer -n "$@"; }
in_peer ip addr add 10.99.0.2/24 dev hs1
in_peer ip link set hs1 up
reach() { ip neigh flush dev hs0; in_peer ip neigh flush dev hs1; in_peer ping -c 2 -i 0.3 -W 1 -q 10.99.0.1 >/dev/null 2>&1; }
says() { if reach; then echo "$1=passes"; else echo "$1=stopped"; fi; }
address() { in_peer ip link set hs1 down; in_peer ip link set hs1 address "$1"; in_peer ip link set hs1 up
            in_peer ip addr add 10.99.0.2/24 dev hs1 2>/dev/null || true; sleep 0.5; }
run() { "$py" -I "$helper" "$@" && echo "$1=0" || echo "$1=$?"; }
kill_watchers() { for p in $(cat "$d/watch-pids" 2>/dev/null); do kill -9 "$p" 2>/dev/null || true; done; rm -f "$d/watch-pids"; }
tables() { echo "tables=$(nft list ruleset | grep -c 'table netdev nizho_hotspot' || true)"; }
cp "$d/active" "$d/active.on"
for i in 1 2 3 4 5 6 7 8 9 10; do reach && break; sleep 0.3; done
reach || { echo "SETUP: no ping before any rule"; exit 9; }

echo "== block"
run block 02:00:00:00:00:0a
nft list table netdev nizho_hotspot
says blocked-address
in_peer ip addr flush dev hs1; in_peer ip addr add 10.99.0.77/24 dev hs1
says blocked-address-other-ip
in_peer ip addr flush dev hs1; in_peer ip addr add 10.99.0.2/24 dev hs1
address 02:00:00:00:00:0c
says changed-address
address 02:00:00:00:00:0a
says back-to-blocked-address

echo "== longer than an entry lives (3 s here): the watcher renews"
sleep 5
says after-the-time-limit

echo "== the watcher dies: the entries lapse by themselves"
kill_watchers
sleep 4
says watcher-dead
run apply
says after-apply

echo "== the hotspot ends and nobody calls the helper"
printf '22222222-2222-3333-4444-555555555555:802-3-ethernet:eth0\n' > "$d/active"
sleep 2
tables
says hotspot-ended

echo "== apply with no hotspot puts nothing on any card"
run apply
tables
says no-hotspot-apply

echo "== first-only, then its watcher dies"
cp "$d/active.on" "$d/active"
python3 -c "import json,sys; p=sys.argv[1]; j=json.load(open(p)); j['connection.id']='Phone Transfer'; json.dump(j, open(p,'w'))" "$d/profile-11111111-2222-3333-4444-555555555555"
run unblock 02:00:00:00:00:0a
run first-only
says first-device
address 02:00:00:00:00:0c
says other-device
kill_watchers
sleep 4
says other-device-after-watcher-died
address 02:00:00:00:00:0a
printf '22222222-2222-3333-4444-555555555555:802-3-ethernet:eth0\n' > "$d/active"
run apply
tables
'''


def userns_works():
    if not all(shutil.which(x) for x in ("unshare", "nft", "ip", "ping", "nsenter")):
        return False
    try:
        r = subprocess.run(["unshare", "-Un", "--map-current-user", "--keep-caps", "nft", "list", "ruleset"],
                           capture_output=True, timeout=20)
        return r.returncode == 0
    except (OSError, subprocess.SubprocessError):
        return False


@unittest.skipUnless(userns_works(), "needs unshare -Un --keep-caps with nft, ip, ping and nsenter")
class RealNft(Base):
    def test_real_rules_stop_the_address_and_only_it(self):
        net = self.root / "sys/class/net"
        shutil.rmtree(net)
        (net / "hs0/phy80211").mkdir(parents=True)
        self.hotspot_on(iface="hs0")
        write_stations(self.dir / "stations-hs0", [A], iface="hs0")
        script = self.dir / "inside.sh"
        script.write_text(INSIDE)
        env = {**self.env(NIZHO_NFT=shutil.which("nft"), NIZHO_HOTSPOT_RULE_SECONDS="3", NIZHO_HOTSPOT_WATCH_EVERY="0.5"),
               "PATH": os.environ["PATH"]}
        r = subprocess.run(["unshare", "-Un", "--map-current-user", "--keep-caps", "sh", str(script), str(self.dir),
                            str(HELPER), sys.executable], env=env, capture_output=True, text=True, timeout=180)
        out = r.stdout
        self.assertEqual(r.returncode, 0, out + r.stderr)
        want = ["block=4",  # no control socket here: traffic stopped, still joined
                "blocked-address=stopped", "blocked-address-other-ip=stopped", "changed-address=passes",
                "back-to-blocked-address=stopped",
                "after-the-time-limit=stopped",  # renewed by the watcher: a block does not lapse while the hotspot is on
                "watcher-dead=passes",           # nobody renews: the kernel drops the entries, nothing stays cut
                "apply=4", "after-apply=stopped",
                "tables=0", "hotspot-ended=passes",  # the watcher removed the table when the hotspot went
                "apply=0", "tables=0", "no-hotspot-apply=passes",
                "unblock=4", "first-only=4", "first-device=passes", "other-device=stopped",
                "other-device-after-watcher-died=passes",  # the first-only rule cannot outlive its watcher either
                "apply=0", "tables=0"]
        lines = [l for l in out.splitlines() if "=" in l and not l.startswith(("==", "\t", " "))]
        self.assertEqual(lines, want, out + r.stderr)
        self.assertIn("ether saddr @blocked drop", out)
        self.assertIn("expires", out)


if __name__ == "__main__":
    unittest.main(verbosity=1)
