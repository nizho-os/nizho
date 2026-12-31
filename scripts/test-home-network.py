#!/usr/bin/env python3
"""The home-network helper against a fake nmcli; never touches the real NetworkManager.

    python3 -I scripts/test-home-network.py
"""
import os
import stat
import subprocess
import tempfile
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
HELPER = ROOT / "system" / "nizho-home-network"
DISPATCHER = ROOT / "system" / "NetworkManager" / "60-nizho-home"

WIFI = "5f693841-2b78-4f80-a3fa-7693ad7133c6"
WIRED = "0a408e41-e53d-3281-a13c-28368a135a3b"
IN_USE = "5f693841-2b78-4f80-a3fa-7693ad7133c7"
BRIDGE = "11111111-2222-3333-4444-555555555555"

# Connections live in $FAKE_DIR/<uuid>/{type,zone,name,active,devices,method,sec,802-1x.*}. Every call is logged.
FAKE = r'''#!/bin/sh
echo "$*" >> "$FAKE_DIR/log"
[ "${FAKE_DOWN:-0}" = 0 ] || exit 8
# NetworkManager gives no answer once (it is starting again).
[ ! -f "$FAKE_DIR/nm-silent" ] || { rm -f "$FAKE_DIR/nm-silent"; exit 8; }
d=$FAKE_DIR
case "$*" in
  "-g UUID,TYPE,ACTIVE,NAME connection show")
    for c in "$d"/c/*; do
      printf '%s:%s:%s:%s\n' "${c##*/}" "$(cat "$c/type")" "$(cat "$c/active")" "$(sed 's/\\/\\\\/g; s/:/\\:/g' "$c/name")"
    done ;;
  "-g UUID,TYPE connection show")
    for c in "$d"/c/*; do printf '%s:%s\n' "${c##*/}" "$(cat "$c/type")"; done ;;
  "-g 802-1x."*" connection show uuid "*) c=$d/c/$6; [ -d "$c" ] || exit 10; cat "$c/$2" 2>/dev/null || true ;;
  "-g connection.zone connection show uuid "*) c=$d/c/$6; [ -d "$c" ] || exit 10; cat "$c/zone" ;;
  "-g ipv4.method connection show uuid "*) c=$d/c/$6; [ -d "$c" ] || exit 10; cat "$c/method" ;;
  "-g 802-11-wireless-security.key-mgmt connection show uuid "*)
    c=$d/c/$6; [ -d "$c" ] && [ "${FAKE_SEC_FAILS:-0}" = 0 ] || exit 10; cat "$c/sec" ;;
  "-g connection.uuid,connection.type,connection.zone connection show uuid "*)
    c=$d/c/$6; [ -d "$c" ] || exit 10; printf '%s\n%s\n%s\n' "$6" "$(cat "$c/type")" "$(cat "$c/zone")" ;;
  "-g GENERAL.DEVICES connection show uuid "*) c=$d/c/$6; cat "$c/devices" ;;
  "connection modify uuid "*) c=$d/c/$4; [ -d "$c" ] || exit 10; [ "${FAKE_MODIFY_FAILS:-0}" = 0 ] || exit 1; printf '%s' "$6" > "$c/zone" ;;
  "device reapply "*)
    [ "${FAKE_REAPPLY_FAILS:-0}" = 0 ] || exit 1
    [ "${FAKE_ZONE_STAYS:-0}" = 0 ] || exit 0
    for c in "$d"/c/*; do [ "$(cat "$c/devices")" != "$3" ] || { z=$(cat "$c/zone"); echo "${z:-nizho}" > "$d/fw-$3"; }; done ;;
  *) exit 2 ;;
esac
'''

# The zone of each card lives in $FAKE_DIR/fw-<card>, apart from what is saved.
FAKE_FIREWALL = r'''#!/bin/sh
echo "firewall-cmd $*" >> "$FAKE_DIR/log"
# firewalld gives no answer once (busy, or starting again).
[ ! -f "$FAKE_DIR/fw-silent" ] || { rm -f "$FAKE_DIR/fw-silent"; exit 1; }
case "$1" in
  # late-fw-<card>: a check that is still running moves the card there just after this look.
  --get-zone-of-interface=*) c=${1#*=}; cat "$FAKE_DIR/fw-$c" 2>/dev/null; r=$?; [ ! -f "$FAKE_DIR/late-fw-$c" ] || mv "$FAKE_DIR/late-fw-$c" "$FAKE_DIR/fw-$c"; [ $r = 0 ] || exit 2 ;;
  --zone=*) case "$2" in --change-interface=*) [ "${FAKE_MOVE_FAILS:-0}" = 0 ] || exit 1; echo "${1#*=}" > "$FAKE_DIR/fw-${2#*=}" ;; *) exit 2 ;; esac ;;
  *) exit 2 ;;
esac
'''

# The router of each card: $FAKE_DIR/gw-<card> holds its address, $FAKE_DIR/mac-<address> what answers there.
# $FAKE_DIR/late-<address> appears as mac-<address> only after a ping.
FAKE_IP = r'''#!/bin/sh
case "$*" in
  "-4 route show default dev "*) [ ! -f "$FAKE_DIR/gw-$6" ] || for g in $(cat "$FAKE_DIR/gw-$6"); do echo "default via $g proto dhcp src 192.168.1.20 metric 100"; done ;;
  "-4 neigh show "*) [ ! -f "$FAKE_DIR/mac-$4" ] || cat "$FAKE_DIR/mac-$4" ;;
  "-o link show") cat "$FAKE_DIR/links" 2>/dev/null || true ;;
  # What the kernel says while "watch" runs; a line "then <router>" is the cable going into that router just then.
  "-o monitor link") while IFS= read -r l; do case $l in "then "*) rm -f "$FAKE_DIR"/mac-*; echo "192.168.1.1 lladdr ${l#then } REACHABLE" > "$FAKE_DIR/mac-192.168.1.1" ;; *) echo "$l" ;; esac; done < "$FAKE_DIR/monitor" ;;
  "-4 neigh flush dev "*) echo "ip $*" >> "$FAKE_DIR/log" ;;
  *) exit 2 ;;
esac
'''
FAKE_PING = r'''#!/bin/sh
for a; do last=$a; done
echo "ping $last" >> "$FAKE_DIR/log"
[ ! -f "$FAKE_DIR/late-$last" ] || mv "$FAKE_DIR/late-$last" "$FAKE_DIR/mac-$last"
'''
HOME_ROUTER, OTHER_ROUTER = "3c:84:6a:11:22:33", "00:1b:21:aa:bb:cc"


class HomeNetwork(unittest.TestCase):
    def setUp(self):
        self._tmp = tempfile.TemporaryDirectory(prefix="nizho-home-network-test-")
        self.dir = Path(self._tmp.name)
        for name, text in (("nmcli", FAKE), ("firewall-cmd", FAKE_FIREWALL), ("ip", FAKE_IP), ("ping", FAKE_PING)):
            fake = self.dir / name
            fake.write_text(text)
            fake.chmod(fake.stat().st_mode | stat.S_IXUSR)
        self.firewall("enp0s3", "nizho")
        self.add(WIFI, "802-11-wireless", "Café: Kim\\x", active="no")
        self.add(WIRED, "802-3-ethernet", "Wired connection 1", active="yes", devices="enp0s3")
        self.add(BRIDGE, "bridge", "br9")
        self.router("enp0s3", HOME_ROUTER)

    def router(self, card, mac, gateway="192.168.1.1", state="REACHABLE", late=False):
        """Plug the card into a network whose router has this hardware address (None: no router)."""
        for old in self.dir.glob("mac-*"):
            old.unlink()
        for old in self.dir.glob("late-*"):
            old.unlink()
        gw = self.dir / f"gw-{card}"
        if mac is None:
            gw.unlink(missing_ok=True)
            return
        gw.write_text(gateway + "\n")
        line = f"{gateway} lladdr {mac} {state}\n" if state != "FAILED" else f"{gateway} FAILED\n"
        (self.dir / f"{'late' if late else 'mac'}-{gateway.split()[0]}").write_text(line)

    def routers(self):
        p = self.dir / "var" / "routers"
        return p.read_text() if p.exists() else ""

    def card_zone(self, card):
        return (self.dir / f"fw-{card}").read_text().strip()

    def tearDown(self):
        self._tmp.cleanup()

    def add(self, uuid, type_, name, zone="", active="no", devices="", method="auto", sec="wpa-psk"):
        c = self.dir / "c" / uuid
        c.mkdir(parents=True)
        for f, v in (("type", type_), ("name", name), ("zone", zone), ("active", active), ("devices", devices), ("method", method), ("sec", sec)):
            (c / f).write_text(v)

    def firewall(self, card, zone):
        (self.dir / f"fw-{card}").write_text(zone + "\n")

    def wifi_in_use(self):
        self.add(IN_USE, "802-11-wireless", "Attic", active="yes", devices="wlan5")
        self.firewall("wlan5", "nizho")

    def counts(self, uuid):
        return next(l.split("\t")[5] for l in self.run_helper("list").stdout.splitlines() if l.startswith(uuid))

    def zone(self, uuid):
        return (self.dir / "c" / uuid / "zone").read_text()

    def run_helper(self, *args, **env):
        e = {"PATH": os.environ["PATH"], "FAKE_DIR": str(self.dir), "NIZHO_HOME_NETWORK_TEST": "1",
             "NIZHO_NMCLI": str(self.dir / "nmcli"), "NIZHO_FIREWALL_CMD": str(self.dir / "firewall-cmd"),
             "NIZHO_HOME_RECORD": str(self.dir / "var" / "unmarked"), "NIZHO_HOME_ROUTERS": str(self.dir / "var" / "routers"),
             "NIZHO_IP": str(self.dir / "ip"), "NIZHO_PING": str(self.dir / "ping"), **env}
        return subprocess.run(["sh", str(HELPER), *args], env=e, capture_output=True, text=True)

    def log(self):
        p = self.dir / "log"
        return p.read_text() if p.exists() else ""

    def test_list_shows_wifi_and_wired_only_with_names_unescaped(self):
        r = self.run_helper("list")
        self.assertEqual(r.returncode, 0, r.stderr)
        rows = sorted(l.split("\t") for l in r.stdout.splitlines())
        self.assertEqual(rows, sorted([[WIFI, "wifi", "no", "no", "yes", "-", "Café: Kim\\x"],
                                       [WIRED, "ethernet", "no", "yes", "yes", "other", "Wired connection 1"]]))

    def test_list_marks_home_networks(self):
        self.run_helper("set", WIFI, "on")
        r = self.run_helper("list")
        self.assertIn(f"{WIFI}\twifi\tyes\tno\tyes\t-\tCafé: Kim\\x", r.stdout.splitlines())

    def test_on_sets_the_home_zone_and_reapplies_an_active_connection(self):
        self.wifi_in_use()
        r = self.run_helper("set", IN_USE, "on")
        self.assertEqual(r.returncode, 0, r.stderr)
        self.assertEqual(self.zone(IN_USE), "nizho-home")
        self.assertIn("device reapply wlan5", self.log())

    def test_off_clears_only_the_home_zone(self):
        self.run_helper("set", WIFI, "on")
        self.assertEqual(self.run_helper("set", WIFI, "off").returncode, 0)
        self.assertEqual(self.zone(WIFI), "")
        (self.dir / "c" / WIFI / "zone").write_text("trusted")
        self.assertEqual(self.run_helper("set", WIFI, "off").returncode, 0)
        self.assertEqual(self.zone(WIFI), "trusted", "a zone set some other way is left alone")

    def test_setting_what_is_already_set_changes_nothing(self):
        self.run_helper("set", WIFI, "on")
        before = self.log().count("connection modify")
        self.assertEqual(self.run_helper("set", WIFI, "on").returncode, 0)
        self.assertEqual(self.log().count("connection modify"), before)

    def test_what_is_already_saved_is_still_asked_of_the_firewall(self):
        self.add(WIFI[:-1] + "9", "802-11-wireless", "In use", zone="nizho-home", active="yes", devices="wlan9")
        self.add(WIFI[:-1] + "8", "802-11-wireless", "Saved off", zone="", active="yes", devices="wlan8")
        for card, uuid, want, ends in (("wlan9", WIFI[:-1] + "9", "on", (("nizho-home", 0), ("nizho", 3), ("", 4))),
                                       ("wlan8", WIFI[:-1] + "8", "off", (("nizho", 0), ("nizho-home", 3), ("", 4)))):
            for zone, code in ends:
                self.firewall(card, zone)
                self.assertEqual(self.run_helper("set", uuid, want).returncode, code, f"{want}, firewall says {zone!r}")
        self.assertEqual(self.log().count("connection modify"), 0)

    def test_only_wifi_and_wired_can_be_home(self):
        r = self.run_helper("set", BRIDGE, "on")
        self.assertEqual(r.returncode, 1)
        self.assertEqual(self.zone(BRIDGE), "")

    def test_a_shared_hotspot_is_neither_listed_nor_marked_home(self):
        hotspot = "22222222-2222-3333-4444-555555555555"
        self.add(hotspot, "802-11-wireless", "Nizho hotspot", active="yes", method="shared")
        self.assertNotIn(hotspot, self.run_helper("list").stdout)
        r = self.run_helper("set", hotspot, "on")
        self.assertEqual(r.returncode, 1)
        self.assertEqual(self.zone(hotspot), "")

    def test_wifi_that_anyone_can_copy_cannot_be_home(self):
        # No password, encrypted without a password, both WEP kinds, and a word this helper does not know.
        for n, sec in enumerate(("", "owe", "none", "ieee8021x", "something-new")):
            uuid = f"33333333-2222-3333-4444-55555555555{n}"
            self.add(uuid, "802-11-wireless", "Free Wi-Fi", sec=sec)
            r = self.run_helper("set", uuid, "on")
            self.assertEqual(r.returncode, 1, sec)
            self.assertIn("no password", r.stderr)
            self.assertEqual(self.zone(uuid), "", sec)
            self.assertIn(f"{uuid}\twifi\tno\tno\tno\t-\tFree Wi-Fi", self.run_helper("list").stdout.splitlines())
        self.assertNotIn("connection modify", self.log())

    def test_wifi_with_a_password_or_company_sign_in_can_be_home(self):
        for n, sec in enumerate(("wpa-psk", "sae", "wpa-eap", "wpa-eap-suite-b-192")):
            uuid = f"33333333-2222-3333-4444-55555555555{n}"
            self.add(uuid, "802-11-wireless", "Home", sec=sec)
            self.assertEqual(self.run_helper("set", uuid, "on").returncode, 0, sec)
            self.assertEqual(self.zone(uuid), "nizho-home", sec)

    def test_an_open_network_marked_before_this_rule_is_shown_and_can_be_unmarked(self):
        old = "33333333-2222-3333-4444-555555555559"
        self.add(old, "802-11-wireless", "Old open", zone="nizho-home", sec="")
        self.assertIn(f"{old}\twifi\tyes\tno\tno\t-\tOld open", self.run_helper("list").stdout.splitlines())
        self.assertEqual(self.run_helper("set", old, "off").returncode, 0)
        self.assertEqual(self.zone(old), "")

    def may(self, uuid):
        return next(l.split("\t")[4] for l in self.run_helper("list").stdout.splitlines() if l.startswith(uuid))

    def test_check_takes_the_mark_off_wifi_without_a_password_and_only_there(self):
        old = "33333333-2222-3333-4444-555555555559"
        self.add(old, "802-11-wireless", "Old open", zone="nizho-home", active="yes", devices="wlan0", sec="")
        self.firewall("wlan0", "nizho-home")
        for uuid in (WIFI, WIRED):
            self.assertEqual(self.run_helper("set", uuid, "on").returncode, 0)
        r = self.run_helper("check")
        self.assertEqual(r.returncode, 0, r.stderr)
        self.assertEqual((self.zone(old), self.zone(WIFI), self.may(WIRED)), ("", "nizho-home", "router"))
        self.assertIn("device reapply wlan0", self.log())
        self.assertIn(old, r.stderr)
        self.assertNotIn("Old open", r.stderr, "the name of a network does not go to the journal")
        self.assertEqual((self.may(old), self.may(WIFI)), ("removed", "yes"))
        again = self.log().count("connection modify")
        self.assertEqual(self.run_helper("check").returncode, 0)
        self.assertEqual((self.log().count("connection modify"), self.may(old)), (again, "removed"))

    def test_check_unmarks_a_network_that_loses_its_password_and_forgets_it_when_it_has_one_again(self):
        self.run_helper("set", WIFI, "on")
        self.assertEqual(self.run_helper("check").returncode, 0)
        self.assertEqual(self.zone(WIFI), "nizho-home")
        sec = self.dir / "c" / WIFI / "sec"
        sec.write_text("")
        self.run_helper("check")
        self.assertEqual((self.zone(WIFI), self.may(WIFI)), ("", "removed"))
        sec.write_text("sae")
        self.assertEqual(self.may(WIFI), "yes")
        self.run_helper("check")
        self.assertEqual((self.dir / "var" / "unmarked").read_text(), "")
        self.assertEqual(self.zone(WIFI), "", "it does not become home again by itself")

    def test_check_leaves_what_it_cannot_read_or_change(self):
        self.run_helper("set", WIFI, "on")
        self.assertEqual(self.run_helper("check", FAKE_SEC_FAILS="1").returncode, 0)
        self.assertEqual(self.zone(WIFI), "nizho-home")
        (self.dir / "c" / WIFI / "sec").write_text("none")
        r = self.run_helper("check", FAKE_MODIFY_FAILS="1")
        self.assertEqual(r.returncode, 1)
        self.assertIn("could not take the home mark off", r.stderr)
        self.assertEqual(self.may(WIFI), "no", "not said to be unmarked")

    def test_another_zone_is_left_alone_by_check(self):
        (self.dir / "c" / WIFI / "zone").write_text("trusted")
        (self.dir / "c" / WIFI / "sec").write_text("")
        self.run_helper("check")
        self.assertEqual((self.zone(WIFI), self.may(WIFI)), ("trusted", "no"))

    def test_company_sign_in_without_a_certificate_is_told_apart(self):
        c = self.dir / "c" / WIFI
        (c / "sec").write_text("wpa-eap")
        for fields, want in (({}, "unchecked"), ({"ca-cert": "/etc/ca.pem"}, "yes"), ({"ca-path": "/etc/ca"}, "yes"),
                             ({"system-ca-certs": "yes"}, "yes"), ({"eap": "pwd"}, "yes")):
            for f, v in {"eap": "peap", "ca-cert": "", "ca-path": "", "system-ca-certs": "no", **fields}.items():
                (c / f"802-1x.{f}").write_text(v)
            self.assertEqual(self.may(WIFI), want, fields)
        self.assertEqual(self.run_helper("set", WIFI, "on").returncode, 0)

    def test_networkmanager_runs_the_check_when_a_connection_comes_up(self):
        script = self.dir / "60"
        script.write_text(DISPATCHER.read_text().replace("/usr/libexec/nizho-home-network", str(self.dir / "stub")))
        stub = self.dir / "stub"
        stub.write_text('#!/bin/sh\necho "$*" >> "$(dirname "$0")/ran"\n')
        stub.chmod(0o755)
        for action in ("down", "pre-up", "dhcp6-change", "connectivity-change", "up"):
            self.assertEqual(subprocess.run(["sh", str(script), "wlan0", action]).returncode, 0)
        self.assertEqual((self.dir / "ran").read_text(), "check\n")
        # The router of a cable is known when its address is, and may change with it.
        for action in ("dhcp4-change", "reapply"):
            self.assertEqual(subprocess.run(["sh", str(script), "enp0s3", action]).returncode, 0)
        self.assertEqual((self.dir / "ran").read_text(), "check\n" * 3)
        build = (ROOT / "Containerfile").read_text()
        folder = "/usr/lib/NetworkManager/dispatcher.d"
        self.assertIn(f"COPY system/NetworkManager/60-nizho-home {folder}/no-wait.d/60-nizho-home\n", build)
        self.assertIn(f"ln -s no-wait.d/60-nizho-home {folder}/60-nizho-home", build)

    # --- a cable is home only on the router it was marked on

    def home_cable(self):
        self.assertEqual(self.run_helper("set", WIRED, "on").returncode, 0)
        self.assertEqual((self.zone(WIRED), self.card_zone("enp0s3")), ("", "nizho-home"))

    def test_a_cable_starts_outside_the_home_zone_and_only_the_router_lets_it_in(self):
        # Whatever zone is saved, NetworkManager puts the card there before there is an address, and again when
        # firewalld was started anew. A router that never answers DHCP could hold a card in the home zone.
        self.home_cable()
        for mark_again in (False, True):
            if mark_again:
                self.assertEqual(self.run_helper("set", WIRED, "on").returncode, 0)
            self.assertEqual(self.zone(WIRED), "")
            self.router("enp0s3", OTHER_ROUTER)
            subprocess.run([str(self.dir / "nmcli"), "device", "reapply", "enp0s3"], env={"PATH": os.environ["PATH"], "FAKE_DIR": str(self.dir)}, check=True)
            self.assertEqual(self.card_zone("enp0s3"), "nizho", "before any check has run")
            self.router("enp0s3", HOME_ROUTER)
            self.assertEqual(self.run_helper("check").returncode, 0)
            self.assertEqual(self.card_zone("enp0s3"), "nizho-home")

    def test_an_old_mark_that_cannot_be_taken_out_is_still_not_home(self):
        (self.dir / "c" / WIRED / "zone").write_text("nizho-home")
        self.firewall("enp0s3", "nizho-home")
        self.assertEqual(self.run_helper("check", FAKE_MODIFY_FAILS="1").returncode, 1)
        self.assertEqual(self.card_zone("enp0s3"), "nizho")

    def test_a_cable_connection_that_is_gone_takes_its_router_with_it(self):
        self.home_cable()
        gone = "99999999-2222-3333-4444-555555555555"
        with open(self.dir / "var" / "routers", "a") as f:
            f.write(f"{gone} {OTHER_ROUTER}\n")
        self.assertEqual(self.run_helper("check").returncode, 0)
        self.assertEqual(self.routers(), f"{WIRED} {HOME_ROUTER}\n")
        self.assertEqual(self.run_helper("check", FAKE_DOWN="1").returncode, 1)
        self.assertEqual(self.routers(), f"{WIRED} {HOME_ROUTER}\n", "NetworkManager away is not a connection gone")

    def test_nobody_else_can_hold_the_lock(self):
        # flock works through a read-only descriptor, so an account that could open the file could stop every check.
        lock = self.dir / "var" / "routers.lock"
        self.home_cable()
        self.assertEqual(stat.S_IMODE(lock.stat().st_mode), 0o600)
        lock.chmod(0o644)
        self.assertEqual(self.run_helper("check").returncode, 0)
        self.assertEqual(stat.S_IMODE(lock.stat().st_mode), 0o600)

    def test_two_cables_are_told_apart(self):
        dock = "22222222-2222-3333-4444-555555555555"
        self.add(dock, "802-3-ethernet", "Dock", active="yes", devices="enp9s0u1")
        self.firewall("enp9s0u1", "nizho")
        (self.dir / "gw-enp9s0u1").write_text("192.168.1.1\n")
        self.home_cable()
        self.assertEqual(self.run_helper("check").returncode, 0)
        self.assertEqual((self.card_zone("enp9s0u1"), self.may(dock)), ("nizho", "yes"), "never marked, though on the same router")

    def test_marking_a_cable_remembers_its_router_and_nothing_else(self):
        self.home_cable()
        self.assertEqual(self.routers(), f"{WIRED} {HOME_ROUTER}\n")
        self.assertIn(f"{WIRED}\tethernet\tyes\tyes\trouter\thome\tWired connection 1", self.run_helper("list").stdout.splitlines())
        self.run_helper("set", WIFI, "on")
        self.assertEqual(self.routers(), f"{WIRED} {HOME_ROUTER}\n", "Wi-Fi has its name and password")

    def test_only_root_reads_the_router_and_list_does_without_it(self):
        # Such an address can be looked up in location lists.
        self.home_cable()
        routers, marks = self.dir / "var" / "routers", self.dir / "var" / "routers.marks"
        self.assertEqual(stat.S_IMODE(routers.stat().st_mode), 0o600)
        self.assertEqual((stat.S_IMODE(marks.stat().st_mode), marks.read_text()), (0o644, f"{WIRED} router\n"))
        routers.chmod(0)  # as every other account sees it
        self.assertIn(f"{WIRED}\tethernet\tyes\tyes\trouter\thome\tWired connection 1", self.run_helper("list").stdout.splitlines())
        routers.chmod(0o600)
        self.assertEqual(self.run_helper("set", WIRED, "off").returncode, 0)
        self.assertEqual(marks.read_text(), "")

    def test_a_list_that_everyone_could_read_is_closed_by_the_next_check(self):
        self.home_cable()
        routers, marks = self.dir / "var" / "routers", self.dir / "var" / "routers.marks"
        routers.chmod(0o644)
        marks.unlink()
        self.assertEqual(self.run_helper("check").returncode, 0)
        self.assertEqual((stat.S_IMODE(routers.stat().st_mode), marks.read_text()), (0o600, f"{WIRED} router\n"))

    def test_the_same_cable_on_another_router_is_not_home(self):
        self.home_cable()
        self.router("enp0s3", OTHER_ROUTER)
        (self.dir / "fw-enp0s3").write_text("nizho-home\n")  # NetworkManager puts it there when the cable goes in
        r = self.run_helper("check")
        self.assertEqual(r.returncode, 0, r.stderr)
        self.assertEqual(self.card_zone("enp0s3"), "nizho")
        self.assertNotIn(OTHER_ROUTER, r.stderr + r.stdout, "the journal gets no address")
        self.assertEqual(self.may(WIRED), "router", "the mark stays for the home router")
        self.assertIn(f"{WIRED}\tethernet\tyes\tyes\trouter\tother\tWired connection 1", self.run_helper("list").stdout.splitlines())
        # Back at home, with the address in capitals as some tools print it.
        self.router("enp0s3", HOME_ROUTER.upper())
        self.assertEqual(self.run_helper("check").returncode, 0)
        self.assertEqual(self.card_zone("enp0s3"), "nizho-home")

    # --- a cable that is pulled

    DOWN = "2: enp0s3: <NO-CARRIER,BROADCAST,MULTICAST,UP> mtu 1500 qdisc fq_codel state DOWN group default \\    link/ether 52:54:00:12:34:56 brd ff:ff:ff:ff:ff:ff"
    UP = "2: enp0s3: <BROADCAST,MULTICAST,UP,LOWER_UP> mtu 1500 qdisc fq_codel state UP group default \\    link/ether 52:54:00:12:34:56 brd ff:ff:ff:ff:ff:ff"

    def watch(self, *lines, links=""):
        (self.dir / "monitor").write_text("".join(l + "\n" for l in lines))
        (self.dir / "links").write_text(links)
        (self.dir / "log").write_text("")
        r = self.run_helper("watch", NIZHO_HOME_WAIT="0", NIZHO_HOME_RETRY="0", NIZHO_SYS=str(self.dir / "sys"))
        self.assertEqual(r.returncode, 0, r.stderr)
        return [l for l in self.log().splitlines() if "--change-interface=" in l]

    def test_a_pulled_cable_leaves_the_home_zone_before_anything_else_is_asked(self):
        # NetworkManager keeps the connection for some seconds when the cable is pulled, and says nothing: the
        # card stayed in the home zone, also on the next router, until an address came (VM, 30 Dec).
        self.home_cable()
        self.assertEqual(self.watch(self.DOWN), ["firewall-cmd --zone=nizho --change-interface=enp0s3"] )
        self.assertEqual(self.card_zone("enp0s3"), "nizho")
        first = self.log().splitlines()
        self.assertEqual(first[0], "firewall-cmd --get-zone-of-interface=enp0s3", "the zone is asked first: no other program in between")
        self.assertIn("firewall-cmd --zone=nizho --change-interface=enp0s3", first[:3], "one question to NetworkManager in between, no more")
        self.assertIn("ip -4 neigh flush dev enp0s3", self.log(), "what the old router answered is forgotten")

    def test_a_cable_pulled_and_put_into_another_router_is_never_home_there(self):
        self.home_cable()
        moves = self.watch(self.DOWN, f"then {OTHER_ROUTER}", self.UP, self.UP)
        self.assertEqual(moves, ["firewall-cmd --zone=nizho --change-interface=enp0s3"], "out once, and never back in")
        self.assertEqual(self.card_zone("enp0s3"), "nizho")
        self.assertEqual(self.may(WIRED), "router", "the mark stays for the home router")

    def test_a_cable_pulled_and_put_back_is_home_again_once_the_router_has_answered(self):
        self.home_cable()
        moves = self.watch(self.DOWN, self.DOWN, f"then {HOME_ROUTER}", self.UP)
        self.assertEqual(moves, ["firewall-cmd --zone=nizho --change-interface=enp0s3", "firewall-cmd --zone=nizho-home --change-interface=enp0s3"])
        self.assertEqual(self.card_zone("enp0s3"), "nizho-home")

    def test_a_cable_already_out_when_the_watch_starts_is_not_home(self):
        self.home_cable()
        self.assertEqual(self.watch(links=self.DOWN + "\n"), ["firewall-cmd --zone=nizho --change-interface=enp0s3"])

    def test_the_watch_touches_only_cables_marked_as_home(self):
        # Wi-Fi marked as home keeps its zone through NetworkManager, which sets it again at each connection.
        self.wifi_in_use()
        self.firewall("wlan5", "nizho-home")
        self.firewall("enp0s3", "work")
        wlan = self.DOWN.replace("enp0s3", "wlan5")
        self.assertEqual(self.watch(wlan, self.DOWN, "Deleted 7: veth0@if2: <BROADCAST> mtu 1500", "nonsense", self.UP), [])
        self.assertEqual((self.card_zone("wlan5"), self.card_zone("enp0s3")), ("nizho-home", "work"))
        # Not marked, yet in the home zone by some other way: not the watch's business either.
        self.firewall("enp0s3", "nizho-home")
        self.assertEqual(self.watch(self.DOWN), [])

    def test_a_card_that_cannot_be_moved_out_is_tried_again_and_reported(self):
        self.home_cable()
        (self.dir / "monitor").write_text(self.DOWN + "\n")
        (self.dir / "links").write_text("")
        (self.dir / "log").write_text("")
        r = self.run_helper("watch", NIZHO_HOME_WAIT="0", NIZHO_HOME_RETRY="0", NIZHO_SYS=str(self.dir / "sys"), FAKE_MOVE_FAILS="1")
        self.assertIn("could not take enp0s3 out of the home zone", r.stderr)
        self.assertGreaterEqual(self.log().count("--zone=nizho --change-interface=enp0s3"), 5, "the kernel may say nothing more: tried again by itself")

    # No answer is "not known", and not known is not "not home" (review of 30 Dec: three ways the card stayed home).

    def test_a_firewall_that_gives_no_answer_once_is_asked_again(self):
        self.home_cable()
        (self.dir / "fw-silent").touch()
        self.watch(self.DOWN)
        self.assertEqual(self.card_zone("enp0s3"), "nizho")

    def test_networkmanager_that_gives_no_answer_at_the_pull_does_not_keep_the_card_home(self):
        self.home_cable()
        (self.dir / "nm-silent").touch()
        self.watch(self.DOWN)
        self.assertEqual(self.card_zone("enp0s3"), "nizho")

    def test_a_check_that_was_running_at_the_pull_does_not_have_the_last_word(self):
        # The check had read the home router and moves the card after the watch looked: the watch waits for the
        # check (the lock) and looks again, also when its first look found the card outside the home zone.
        self.home_cable()
        self.firewall("enp0s3", "nizho")
        (self.dir / "late-fw-enp0s3").write_text("nizho-home\n")
        self.watch(self.DOWN)
        self.assertEqual(self.card_zone("enp0s3"), "nizho")

    def test_the_carrier_back_asks_for_every_marked_cable_also_after_the_watch_was_started_again(self):
        # A watch that was started again knows nothing of what it took out before.
        self.home_cable()
        self.firewall("enp0s3", "nizho")
        self.assertEqual(self.watch(links=self.UP + "\n"), ["firewall-cmd --zone=nizho-home --change-interface=enp0s3"])
        self.firewall("enp0s3", "nizho")
        self.assertEqual(self.watch(self.UP), ["firewall-cmd --zone=nizho-home --change-interface=enp0s3"])

    def test_without_a_marked_cable_the_watch_starts_no_program_at_all(self):
        # Most computers: nothing is marked, and containers bring cards without carrier by the dozen.
        self.firewall("enp0s3", "nizho-home")
        veth = [self.DOWN.replace("enp0s3", f"veth{i}") for i in range(30)]
        self.assertEqual(self.watch(self.DOWN, self.UP, *veth, links="".join(v + "\n" for v in veth)), [])
        self.assertEqual(self.log(), "")
        # Marked, then unmarked: the empty list counts as none.
        self.assertEqual(self.run_helper("set", WIRED, "on").returncode, 0)
        self.assertEqual(self.run_helper("set", WIRED, "off").returncode, 0)
        self.watch(self.DOWN, self.UP)
        self.assertEqual(self.log(), "")

    def test_wifi_marked_as_home_is_left_alone_beside_a_marked_cable(self):
        self.home_cable()
        self.wifi_in_use()
        self.firewall("wlan5", "nizho-home")
        self.assertEqual(self.watch(self.DOWN.replace("enp0s3", "wlan5")), [])
        self.assertEqual(self.card_zone("wlan5"), "nizho-home")

    def test_many_changes_in_a_row_count_once_with_the_state_of_now(self):
        # A loose plug: the kernel says down, up, down ... ten times a second. Only what is true now counts, read
        # from /sys, so the watch does not work through old lines while the cable is pulled for good.
        self.home_cable()
        card = self.dir / "sys" / "enp0s3"
        card.mkdir(parents=True)
        (card / "carrier").write_text("0\n")
        (card / "carrier_changes").write_text("41\n")
        self.watch(*[self.DOWN, self.UP] * 40)
        self.assertEqual(self.card_zone("enp0s3"), "nizho", "the lines said up last; the card has no carrier")
        asked = self.log().count("--get-zone-of-interface=enp0s3")
        self.assertLessEqual(asked, 2, "one look and the look behind the lock, for 80 lines")
        # The next real change is dealt with again.
        self.firewall("enp0s3", "nizho-home")
        (card / "carrier_changes").write_text("42\n")
        self.watch(self.DOWN)
        self.assertEqual(self.card_zone("enp0s3"), "nizho")

    def test_the_watch_runs_from_the_first_start_and_comes_back(self):
        unit = (ROOT / "system/systemd/nizho-home-watch.service").read_text().splitlines()
        self.assertIn("ExecStart=/usr/libexec/nizho-home-network watch", unit)
        self.assertIn("Restart=always", unit)
        build = (ROOT / "Containerfile").read_text()
        self.assertIn("COPY system/systemd/nizho-home-watch.service /usr/lib/systemd/system/nizho-home-watch.service\n", build)
        self.assertRegex(build, r"systemctl enable [^\n]*\bnizho-home-watch\.service")

    def test_a_router_that_cannot_be_read_is_not_home(self):
        self.home_cable()
        cases = {"no router": lambda: self.router("enp0s3", None),
                 "it does not answer": lambda: self.router("enp0s3", HOME_ROUTER, state="FAILED"),
                 "not an address": lambda: self.router("enp0s3", "3c:84:6a:11:22"),
                 "all zeros": lambda: self.router("enp0s3", "00:00:00:00:00:00"),
                 "more than an address": lambda: self.router("enp0s3", HOME_ROUTER + ":44"),
                 "another gateway first": lambda: (self.router("enp0s3", HOME_ROUTER, gateway="192.168.1.1"),
                                                   (self.dir / "gw-enp0s3").write_text("10.0.0.1\n192.168.1.1\n"))}
        for why, plug in cases.items():
            (self.dir / "fw-enp0s3").write_text("nizho-home\n")
            plug()
            self.assertEqual(self.run_helper("check").returncode, 0, why)
            self.assertEqual(self.card_zone("enp0s3"), "nizho", why)

    def test_a_router_that_answers_only_when_asked_is_found(self):
        self.home_cable()
        (self.dir / "fw-enp0s3").write_text("nizho-home\n")
        self.router("enp0s3", HOME_ROUTER, late=True)
        self.assertEqual(self.run_helper("check").returncode, 0)
        self.assertEqual(self.card_zone("enp0s3"), "nizho-home")
        self.assertIn("ping 192.168.1.1", self.log())

    def test_a_cable_marked_before_routers_were_remembered_is_not_home_until_marked_again(self):
        (self.dir / "c" / WIRED / "zone").write_text("nizho-home")
        self.firewall("enp0s3", "nizho-home")
        self.assertEqual(self.run_helper("check").returncode, 0)
        self.assertEqual((self.card_zone("enp0s3"), self.zone(WIRED), self.routers()), ("nizho", "", f"{WIRED} -\n"))
        self.assertIn(f"{WIRED}\tethernet\tyes\tyes\tunconfirmed\tother\tWired connection 1", self.run_helper("list").stdout.splitlines())
        self.assertEqual(self.run_helper("set", WIRED, "on").returncode, 0)
        self.assertEqual((self.routers(), self.card_zone("enp0s3")), (f"{WIRED} {HOME_ROUTER}\n", "nizho-home"))

    def test_a_cable_without_a_readable_router_cannot_be_marked(self):
        for plug in (lambda: self.router("enp0s3", None), lambda: self.router("enp0s3", HOME_ROUTER, state="FAILED")):
            plug()
            r = self.run_helper("set", WIRED, "on")
            self.assertEqual(r.returncode, 1)
            self.assertIn("nothing was changed", r.stderr)
            self.assertEqual((self.zone(WIRED), self.routers(), self.card_zone("enp0s3")), ("", "", "nizho"))
        (self.dir / "c" / WIRED / "devices").write_text("")  # saved, cable not in
        self.assertEqual(self.run_helper("set", WIRED, "on").returncode, 1)

    def test_off_forgets_the_router_and_marking_again_takes_the_new_one(self):
        self.home_cable()
        self.assertEqual(self.run_helper("set", WIRED, "off").returncode, 0)
        self.assertEqual((self.zone(WIRED), self.routers(), self.card_zone("enp0s3")), ("", "", "nizho"))
        self.router("enp0s3", OTHER_ROUTER)
        self.home_cable()
        self.assertEqual(self.routers(), f"{WIRED} {OTHER_ROUTER}\n")

    def test_a_mark_that_could_not_be_saved_leaves_no_router(self):
        (self.dir / "file").write_text("")
        self.assertEqual(self.run_helper("set", WIRED, "on", NIZHO_HOME_ROUTERS=str(self.dir / "file" / "routers")).returncode, 1)
        (self.dir / "c" / WIRED / "zone").write_text("trusted")
        self.assertEqual(self.run_helper("set", WIRED, "on", FAKE_MODIFY_FAILS="1").returncode, 1)
        self.assertEqual((self.zone(WIRED), self.routers(), self.card_zone("enp0s3")), ("trusted", "", "nizho"))

    def test_a_firewall_that_does_not_move_the_card_is_reported(self):
        self.home_cable()
        self.router("enp0s3", OTHER_ROUTER)
        r = self.run_helper("check", FAKE_MOVE_FAILS="1")
        self.assertEqual(r.returncode, 1)
        self.assertIn("could not put the card", r.stderr)

    def test_a_list_of_routers_that_was_tampered_with_gives_nothing_away(self):
        self.home_cable()
        self.router("enp0s3", OTHER_ROUTER)
        for text in (f"{WIRED} {HOME_ROUTER} {OTHER_ROUTER}\n", f"{WIRED}\n", f"x {OTHER_ROUTER}\n", f"{WIRED} *\n", ""):
            (self.dir / "var" / "routers").write_text(text)
            (self.dir / "fw-enp0s3").write_text("nizho-home\n")
            self.assertEqual(self.run_helper("check").returncode, 0, text)
            self.assertEqual(self.card_zone("enp0s3"), "nizho", text)

    def test_unreadable_protection_changes_nothing(self):
        r = self.run_helper("set", WIFI, "on", FAKE_SEC_FAILS="1")
        self.assertEqual(r.returncode, 1)
        self.assertIn("could not read", r.stderr)
        self.assertEqual(self.zone(WIFI), "")

    def test_only_uuids_are_accepted(self):
        for bad in ("Wired connection 1", "x; rm -rf /", "--help", WIFI.upper(), WIFI + "0", "", "../" + WIFI):
            r = self.run_helper("set", bad, "on")
            self.assertEqual(r.returncode, 1, bad)
        self.assertNotIn("connection modify", self.log())

    def test_unknown_connection_and_bad_usage(self):
        self.assertEqual(self.run_helper("set", "00000000-0000-0000-0000-000000000000", "on").returncode, 1)
        for args in ((), ("set", WIFI), ("set", WIFI, "yes"), ("list", "extra"), ("check", "extra"), ("on",)):
            self.assertEqual(self.run_helper(*args).returncode, 2, args)

    def test_a_failed_change_reports_and_a_failed_reapply_still_saves(self):
        self.wifi_in_use()
        r = self.run_helper("set", IN_USE, "on", FAKE_MODIFY_FAILS="1")
        self.assertEqual(r.returncode, 1)
        self.assertEqual(self.zone(IN_USE), "")
        r = self.run_helper("set", IN_USE, "on", FAKE_REAPPLY_FAILS="1")
        self.assertEqual(r.returncode, 3)
        self.assertEqual((self.zone(IN_USE), self.counts(IN_USE)), ("nizho-home", "other"))
        self.assertIn("next time", r.stderr)

    def test_off_that_does_not_reach_the_running_connection_is_told(self):
        self.wifi_in_use()
        # The change is not taken, or taken without effect: what counts is the zone the firewall has.
        for how in ("FAKE_REAPPLY_FAILS", "FAKE_ZONE_STAYS"):
            self.assertEqual(self.run_helper("set", IN_USE, "on").returncode, 0)
            self.assertEqual(self.counts(IN_USE), "home")
            r = self.run_helper("set", IN_USE, "off", **{how: "1"})
            self.assertEqual(r.returncode, 3, how)
            self.assertEqual((self.zone(IN_USE), self.counts(IN_USE)), ("", "home"), how)
        # Connected again.
        self.firewall("wlan5", "nizho")
        self.assertEqual(self.counts(IN_USE), "other")

    def test_a_zone_that_cannot_be_read_is_not_taken_for_done(self):
        self.wifi_in_use()
        self.run_helper("set", IN_USE, "on")
        (self.dir / "fw-wlan5").unlink()
        r = self.run_helper("set", IN_USE, "off", FAKE_ZONE_STAYS="1")
        self.assertEqual((r.returncode, self.zone(IN_USE), self.counts(IN_USE)), (4, "", "unknown"))
        self.assertIn("could not be read", r.stderr)

    def test_check_says_when_the_mark_it_took_off_still_counts(self):
        old = "33333333-2222-3333-4444-555555555559"
        self.add(old, "802-11-wireless", "Old open", zone="nizho-home", active="yes", devices="wlan0", sec="")
        self.firewall("wlan0", "nizho-home")
        r = self.run_helper("check", FAKE_REAPPLY_FAILS="1")
        self.assertEqual((r.returncode, self.zone(old), self.may(old), self.counts(old)), (0, "", "removed", "home"))
        self.assertIn("next time", r.stderr)

    def test_networkmanager_down_is_an_error(self):
        self.assertEqual(self.run_helper("list", FAKE_DOWN="1").returncode, 1)
        self.assertEqual(self.run_helper("set", WIFI, "on", FAKE_DOWN="1").returncode, 1)

    def test_set_needs_root_outside_tests(self):
        if os.geteuid() == 0:
            self.skipTest("running as root")
        for args in (("set", WIFI, "on"), ("check",)):
            r = subprocess.run(["sh", str(HELPER), *args], env={"PATH": "/nonexistent:/usr/bin"}, capture_output=True, text=True)
            self.assertEqual(r.returncode, 77)


if __name__ == "__main__":
    unittest.main()
