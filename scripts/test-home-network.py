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
BRIDGE = "11111111-2222-3333-4444-555555555555"

# Connections live in $FAKE_DIR/<uuid>/{type,zone,name,active,devices,method,sec,802-1x.*}. Every call is logged.
FAKE = r'''#!/bin/sh
echo "$*" >> "$FAKE_DIR/log"
[ "${FAKE_DOWN:-0}" = 0 ] || exit 8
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
case "$1" in --get-zone-of-interface=*) cat "$FAKE_DIR/fw-${1#*=}" 2>/dev/null || exit 2 ;; *) exit 2 ;; esac
'''


class HomeNetwork(unittest.TestCase):
    def setUp(self):
        self._tmp = tempfile.TemporaryDirectory(prefix="nizho-home-network-test-")
        self.dir = Path(self._tmp.name)
        for name, text in (("nmcli", FAKE), ("firewall-cmd", FAKE_FIREWALL)):
            fake = self.dir / name
            fake.write_text(text)
            fake.chmod(fake.stat().st_mode | stat.S_IXUSR)
        self.firewall("enp0s3", "nizho")
        self.add(WIFI, "802-11-wireless", "Café: Ram\\x", active="no")
        self.add(WIRED, "802-3-ethernet", "Wired connection 1", active="yes", devices="enp0s3")
        self.add(BRIDGE, "bridge", "br9")

    def tearDown(self):
        self._tmp.cleanup()

    def add(self, uuid, type_, name, zone="", active="no", devices="", method="auto", sec="wpa-psk"):
        c = self.dir / "c" / uuid
        c.mkdir(parents=True)
        for f, v in (("type", type_), ("name", name), ("zone", zone), ("active", active), ("devices", devices), ("method", method), ("sec", sec)):
            (c / f).write_text(v)

    def firewall(self, card, zone):
        (self.dir / f"fw-{card}").write_text(zone + "\n")

    def counts(self, uuid):
        return next(l.split("\t")[5] for l in self.run_helper("list").stdout.splitlines() if l.startswith(uuid))

    def zone(self, uuid):
        return (self.dir / "c" / uuid / "zone").read_text()

    def run_helper(self, *args, **env):
        e = {"PATH": os.environ["PATH"], "FAKE_DIR": str(self.dir), "NIZHO_HOME_NETWORK_TEST": "1",
             "NIZHO_NMCLI": str(self.dir / "nmcli"), "NIZHO_FIREWALL_CMD": str(self.dir / "firewall-cmd"),
             "NIZHO_HOME_RECORD": str(self.dir / "var" / "unmarked"), **env}
        return subprocess.run(["sh", str(HELPER), *args], env=e, capture_output=True, text=True)

    def log(self):
        p = self.dir / "log"
        return p.read_text() if p.exists() else ""

    def test_list_shows_wifi_and_wired_only_with_names_unescaped(self):
        r = self.run_helper("list")
        self.assertEqual(r.returncode, 0, r.stderr)
        rows = sorted(l.split("\t") for l in r.stdout.splitlines())
        self.assertEqual(rows, sorted([[WIFI, "wifi", "no", "no", "yes", "-", "Café: Ram\\x"],
                                       [WIRED, "ethernet", "no", "yes", "yes", "other", "Wired connection 1"]]))

    def test_list_marks_home_networks(self):
        self.run_helper("set", WIFI, "on")
        r = self.run_helper("list")
        self.assertIn(f"{WIFI}\twifi\tyes\tno\tyes\t-\tCafé: Ram\\x", r.stdout.splitlines())

    def test_on_sets_the_home_zone_and_reapplies_an_active_connection(self):
        r = self.run_helper("set", WIRED, "on")
        self.assertEqual(r.returncode, 0, r.stderr)
        self.assertEqual(self.zone(WIRED), "nizho-home")
        self.assertIn("device reapply enp0s3", self.log())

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
        self.assertEqual((self.zone(old), self.zone(WIFI), self.zone(WIRED)), ("", "nizho-home", "nizho-home"))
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
        for action in ("down", "pre-up", "dhcp4-change", "up"):
            self.assertEqual(subprocess.run(["sh", str(script), "wlan0", action]).returncode, 0)
        self.assertEqual((self.dir / "ran").read_text(), "check\n")
        build = (ROOT / "Containerfile").read_text()
        folder = "/usr/lib/NetworkManager/dispatcher.d"
        self.assertIn(f"COPY system/NetworkManager/60-nizho-home {folder}/no-wait.d/60-nizho-home\n", build)
        self.assertIn(f"ln -s no-wait.d/60-nizho-home {folder}/60-nizho-home", build)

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
        r = self.run_helper("set", WIRED, "on", FAKE_MODIFY_FAILS="1")
        self.assertEqual(r.returncode, 1)
        self.assertEqual(self.zone(WIRED), "")
        r = self.run_helper("set", WIRED, "on", FAKE_REAPPLY_FAILS="1")
        self.assertEqual(r.returncode, 3)
        self.assertEqual((self.zone(WIRED), self.counts(WIRED)), ("nizho-home", "other"))
        self.assertIn("next time", r.stderr)

    def test_off_that_does_not_reach_the_running_connection_is_told(self):
        # The change is not taken, or taken without effect: what counts is the zone the firewall has.
        for how in ("FAKE_REAPPLY_FAILS", "FAKE_ZONE_STAYS"):
            self.assertEqual(self.run_helper("set", WIRED, "on").returncode, 0)
            self.assertEqual(self.counts(WIRED), "home")
            r = self.run_helper("set", WIRED, "off", **{how: "1"})
            self.assertEqual(r.returncode, 3, how)
            self.assertEqual((self.zone(WIRED), self.counts(WIRED)), ("", "home"), how)
        # Connected again.
        self.firewall("enp0s3", "nizho")
        self.assertEqual(self.counts(WIRED), "other")

    def test_a_zone_that_cannot_be_read_is_not_taken_for_done(self):
        self.run_helper("set", WIRED, "on")
        (self.dir / "fw-enp0s3").unlink()
        r = self.run_helper("set", WIRED, "off", FAKE_ZONE_STAYS="1")
        self.assertEqual((r.returncode, self.zone(WIRED), self.counts(WIRED)), (4, "", "unknown"))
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
