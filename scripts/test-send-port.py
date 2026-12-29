#!/usr/bin/env python3
"""The Send to phone port helper against fake firewall-cmd, ss, ip and uptime; never touches the real firewall.

    python3 -I scripts/test-send-port.py

Cases are independent (each has its own directory) and run at the same time.
"""
import os
import select
import signal
import stat
import subprocess
import sys
import tempfile
import time
import unittest
import uuid
import xml.etree.ElementTree as ET
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
HELPER = ROOT / "system" / "nizho-send-port"
POLICY = ROOT / "system" / "polkit" / "org.nizho.send-port.policy"

IFACE, ADDRESS, PORT, UID, ZONE = "wlan0", "192.0.2.120", "42167", "1000", "nizho"
# Every process a helper starts inherits this, so leftovers can be found at the end.
MARK = f"NIZHO_SEND_PORT_MARK={uuid.uuid4().hex}"
CALLS = []  # every firewall-cmd call of every case

FAKES = {
    "firewall-cmd": r'''#!/bin/sh
d=$FAKE_DIR
echo "$*" >> "$d/log"
[ ! -e /proc/self/fd/9 ] || echo "fd 9 inherited" >> "$d/leak"
case "$*" in
  --get-zone-of-interface=*)
    [ ! -e "$d/no-answer" ] || { echo x >> "$d/unanswered"; exit 252; }
    z=$(cat "$d/zone"); [ -n "$z" ] || { echo "no zone" >&2; exit 2; }; echo "$z" ;;
  *--add-rich-rule=*)
    cp "$d/run/send-port" "$d/state-at-add" 2>/dev/null
    [ ! -e "$d/add-fails" ] || exit 252
    [ ! -e "$d/add-slow" ] || { : > "$d/adding"; sleep 2; }
    r=${2#--add-rich-rule=}; printf '%s %s\n' "$1" "$r" >> "$d/rules" ;;
  *--remove-rich-rule=*)
    [ ! -e "$d/remove-fails" ] || exit 252
    r=${2#--remove-rich-rule=}; grep -vxF -e "$1 $r" "$d/rules" > "$d/rules.new"; mv "$d/rules.new" "$d/rules" ;;
  *--query-rich-rule=*)
    [ ! -e "$d/query-crashes" ] || exit 1
    [ ! -e "$d/no-answer" ] || exit 252
    r=${2#--query-rich-rule=}
    if grep -qxF -e "$1 $r" "$d/rules"; then echo yes; else echo no; exit 1; fi ;;
  *) exit 2 ;;
esac
''',
    "ss": r'''#!/bin/sh
[ ! -e /proc/self/fd/9 ] || echo "fd 9 inherited" >> "$FAKE_DIR/leak"
case "$*" in
  -Hltne) cat "$FAKE_DIR/sockets" ;;
  -Hlune) cat "$FAKE_DIR/udp" 2>/dev/null ;;
  *) exit 1 ;;
esac
''',
    "ip": r'''#!/bin/sh
[ "$1 $2 $3 $4 $5" = "-o -4 addr show dev" ] || exit 1
printf '2: %s    inet %s/24 brd 192.0.2.255 scope global %s\\       valid_lft forever\n' "$6" "$(cat "$FAKE_DIR/addr")" "$6"
''',
}


def line(local, field6=f"uid:{UID}", cgroup="/user.slice/app.scope"):
    fields = f"LISTEN 0      128    {local} 0.0.0.0:* " + (f"{field6} " if field6 else "")
    return fields + f"ino:1099408 sk:1002 cgroup:{cgroup} <->\n"


def rich(address=ADDRESS, port=PORT):
    return f'rule family="ipv4" destination address="{address}" port port="{port}" protocol="tcp" accept'


# The mDNS group: what a phone that scanned a Quick Share code answers to.
GROUP, MDNS = "224.0.0.251", "5353"
GROUP_RULE = f'rule family="ipv4" destination address="{GROUP}" port port="{MDNS}" protocol="udp" accept'


class SendPort(unittest.TestCase):
    def setUp(self):
        self._tmp = tempfile.TemporaryDirectory(prefix="nizho-send-port-test-")
        self.dir = Path(self._tmp.name)
        for name, text in FAKES.items():
            f = self.dir / name
            f.write_text(text)
            f.chmod(f.stat().st_mode | stat.S_IXUSR)
        self.run_dir = self.dir / "run"
        self.state = self.run_dir / "send-port"
        self.put("quick", "")
        (self.dir / "quick").chmod(0o755)
        self.put("rules", "")
        self.put("zone", ZONE)
        self.put("addr", ADDRESS)
        self.put("uptime", "1000.57 4000.00\n")
        self.listen(line(f"{ADDRESS}%{IFACE}:{PORT}"))
        self.procs = []

    def tearDown(self):
        for p in self.procs:
            if p.poll() is None:
                p.stdin.close()
                try:
                    p.wait(15)
                except subprocess.TimeoutExpired:
                    p.kill()
                    p.wait()
            for f in (p.stdin, p.stdout, p.stderr):
                f.close()
        CALLS.extend(self.log())
        leaked = (self.dir / "leak").exists()
        self._tmp.cleanup()
        self.assertFalse(leaked, "a child inherited the lock")

    def put(self, name, text):
        tmp = self.dir / (name + ".tmp")
        tmp.write_text(text)
        os.replace(tmp, self.dir / name)

    def listen(self, text):
        self.put("sockets", text)

    def log(self):
        p = self.dir / "log"
        return p.read_text().splitlines() if p.exists() else []

    def rules(self):
        return (self.dir / "rules").read_text().splitlines()

    def env(self, uid=UID, test=True):
        name, value = MARK.split("=")
        e = {"PATH": os.environ["PATH"], "FAKE_DIR": str(self.dir), name: value,
             "NIZHO_SEND_PORT_RUN": str(self.run_dir), "NIZHO_FIREWALL_CMD": str(self.dir / "firewall-cmd"),
             "NIZHO_SS": str(self.dir / "ss"), "NIZHO_IP": str(self.dir / "ip"),
             "NIZHO_UPTIME": str(self.dir / "uptime"), "NIZHO_SEND_PORT_QUICK": str(self.dir / "quick")}
        if test:
            e["NIZHO_SEND_PORT_TEST"] = "1"
        if uid is not None:
            e["PKEXEC_UID"] = uid
        return e

    def start(self, args=(IFACE, ADDRESS, PORT), **env):
        p = subprocess.Popen(["sh", str(HELPER), *args], env=self.env(**env), stdin=subprocess.PIPE,
                             stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True)
        self.procs.append(p)
        return p

    def opened(self, p):
        self.assertTrue(select.select([p.stdout], [], [], 10)[0], "the helper printed nothing")
        said = p.stdout.readline()
        self.assertEqual(said, "open\n", p.stderr.read() if not said else said)
        return p

    def ends(self, p, code=0, within=15):
        try:
            self.assertEqual(p.wait(within), code, p.stderr.read())
        except subprocess.TimeoutExpired:
            self.fail(f"still open after {within} s")

    def closed(self):
        self.assertEqual(self.rules(), [])
        self.assertFalse(self.state.exists())

    # The fakes accept whatever is passed, so only the check under test can refuse.
    def refused(self, args=(IFACE, ADDRESS, PORT), uid=UID, code=2):
        p = self.start(args, uid=uid)
        try:
            out, err = p.communicate(timeout=8)
        except subprocess.TimeoutExpired:
            self.fail(f"accepted {args!r} uid={uid!r}")
        self.assertEqual((p.returncode, out), (code, ""), f"{args!r} uid={uid!r}: {err}")
        self.assertEqual([c for c in self.log() if "rich-rule" in c], [])
        self.assertFalse(self.state.exists())

    def accepting(self, iface=IFACE, address=ADDRESS, port=PORT, field6=f"uid:{UID}"):
        self.put("addr", address)
        self.listen(line(f"{address}%{iface}:{port}", field6))
        return (iface, address, port)

    # --- opening and closing

    def test_exact_calls_and_the_state_file_is_written_first(self):
        p = self.opened(self.start())
        self.assertEqual(self.log(), [f"--get-zone-of-interface={IFACE}",
                                      f"--zone={ZONE} --add-rich-rule={rich()} --timeout=1800"])
        # With the helper's process number and when that process started, so that a dead one is told apart.
        started = Path(f"/proc/{p.pid}/stat").read_text().rsplit(")", 1)[1].split()[19]
        said = f"{ZONE} {ADDRESS} {PORT} 2800 {p.pid} {started}\n"
        self.assertEqual((self.dir / "state-at-add").read_text(), said)
        self.assertEqual(self.state.read_text(), said)
        self.assertEqual(stat.S_IMODE(self.state.stat().st_mode), 0o644)
        p.stdin.close()
        self.ends(p, within=3)
        self.assertEqual(self.log()[2:], [f"--zone={ZONE} --remove-rich-rule={rich()}",
                                          f"--zone={ZONE} --query-rich-rule={rich()}"])
        self.closed()

    def test_home_and_hotspot_zones_are_used_as_found(self):
        for zone in ("nizho-home", "nm-shared"):
            self.put("zone", zone)
            p = self.opened(self.start())
            self.assertEqual(self.rules(), [f"--zone={zone} {rich()}"])
            p.stdin.close()
            self.ends(p)
            self.closed()

    def test_data_on_stdin_does_not_close(self):
        p = self.opened(self.start())
        p.stdin.write("hello\n")
        p.stdin.flush()
        time.sleep(1)
        self.assertIsNone(p.poll())
        p.stdin.close()
        self.ends(p, within=3)
        self.closed()

    def by_signal(self, sig):
        p = self.opened(self.start())
        time.sleep(0.5)
        t = time.monotonic()
        p.send_signal(sig)
        self.ends(p, within=5)
        self.assertLess(time.monotonic() - t, 1)
        self.closed()

    def test_term_closes_within_a_second(self):
        self.by_signal(signal.SIGTERM)

    def test_int_closes(self):
        self.by_signal(signal.SIGINT)

    def test_hup_closes(self):
        self.by_signal(signal.SIGHUP)

    def test_a_window_that_stopped_reading_still_gets_the_port_closed(self):
        p = self.start()
        p.stdout.close()
        self.ends(p, code=1, within=5)
        self.closed()

    def test_stays_open_past_one_round_then_closes_on_stdin_end(self):
        p = self.opened(self.start())
        time.sleep(11)
        self.assertIsNone(p.poll())
        self.assertEqual(len(self.rules()), 1)
        p.stdin.close()
        self.ends(p, within=3)
        self.closed()

    def test_closes_at_the_end_time(self):
        p = self.opened(self.start())
        self.put("uptime", "2790.00 4000.00\n")
        time.sleep(11)
        self.assertIsNone(p.poll(), "the code ends after ten minutes, the port only after thirty")
        self.put("uptime", "2795.00 4000.00\n")
        self.ends(p, within=13)
        self.closed()

    def test_closes_when_the_address_is_gone(self):
        p = self.opened(self.start())
        self.put("addr", "192.0.2.121")
        self.ends(p, within=13)
        self.closed()

    def test_closes_when_the_interface_is_in_another_zone(self):
        for zone in ("nizho-home", ""):
            self.put("zone", ZONE)
            p = self.opened(self.start())
            self.put("zone", zone)
            self.ends(p, within=13)
            self.closed()

    def test_closes_when_the_rule_is_gone(self):
        p = self.opened(self.start())
        self.put("rules", "")  # as after a firewalld reload
        self.ends(p, within=13)
        self.closed()

    def test_a_firewall_that_does_not_answer_is_asked_once_more(self):
        p = self.opened(self.start())
        self.put("no-answer", "")
        for _ in range(300):
            if (self.dir / "unanswered").exists():
                break
            time.sleep(0.05)
        (self.dir / "no-answer").unlink()
        time.sleep(11)
        self.assertIsNone(p.poll(), "one missing answer is not a reason to stop a download")
        self.put("no-answer", "")
        self.ends(p, code=1, within=24)
        self.assertFalse(self.state.exists())

    def test_closes_when_the_listener_disappears(self):
        p = self.opened(self.start())
        self.listen("")
        self.ends(p, within=13)
        self.closed()

    def test_closes_when_another_program_of_the_same_user_takes_the_port(self):
        p = self.opened(self.start())
        self.listen(line(f"{ADDRESS}%{IFACE}:{PORT}").replace("ino:1099408", "ino:1099409"))
        self.ends(p, within=13)
        self.closed()

    def test_refuses_a_socket_without_a_number(self):
        for number in ("", "ino:0 ", "ino:x "):
            self.listen(line(f"{ADDRESS}%{IFACE}:{PORT}").replace("ino:1099408 ", number))
            self.refused()

    def test_closes_when_another_user_takes_the_port(self):
        p = self.opened(self.start())
        self.listen(line(f"{ADDRESS}%{IFACE}:{PORT}", "uid:1001"))
        self.ends(p, within=13)
        self.closed()

    def test_failed_add_leaves_no_state_file(self):
        self.put("add-fails", "")
        p = self.start()
        self.ends(p, code=1, within=5)
        self.assertEqual(p.stdout.read(), "")
        self.assertTrue((self.dir / "state-at-add").exists())
        self.closed()

    def test_term_during_a_slow_add_leaves_nothing(self):
        self.put("add-slow", "")
        p = self.start()
        for _ in range(500):
            if (self.dir / "adding").exists():
                break
            time.sleep(0.01)
        p.send_signal(signal.SIGTERM)
        self.ends(p, within=6)
        self.assertEqual(p.stdout.read(), "")
        self.assertIn(f"--zone={ZONE} --remove-rich-rule={rich()}", self.log())
        self.closed()

    def test_a_rule_that_may_still_be_there_is_not_vouched_for(self):
        p = self.opened(self.start())
        self.put("query-crashes", "")
        p.stdin.close()
        self.ends(p, code=1, within=5)
        self.assertFalse(self.state.exists())

    def test_the_lock_file_is_private(self):
        self.run_dir.mkdir()
        lock = self.run_dir / "send-port.lock"
        lock.touch()
        lock.chmod(0o644)  # as an older run would have left it
        for _ in range(2):
            p = self.opened(self.start())
            self.assertEqual(stat.S_IMODE(lock.stat().st_mode), 0o600)
            p.stdin.close()
            self.ends(p)
            lock.unlink()

    def test_failed_remove_drops_the_state_file(self):
        """nizhod removes a rule that no state file names. With the file it would call the rule right."""
        p = self.opened(self.start())
        self.put("remove-fails", "")
        p.stdin.close()
        self.ends(p, code=1, within=5)
        self.assertEqual(len(self.rules()), 1)
        self.assertFalse(self.state.exists())

    def test_a_leftover_that_cannot_be_removed_stops_the_next_call_once(self):
        p = self.opened(self.start())
        p.kill()
        p.wait()
        self.put("remove-fails", "")
        again = self.start()
        self.ends(again, code=1, within=5)
        self.assertFalse(self.state.exists())
        (self.dir / "remove-fails").unlink()
        third = self.opened(self.start())
        third.stdin.close()
        self.ends(third)
        self.closed()
        p.stdin.close()

    def test_second_call_is_turned_away_and_changes_nothing(self):
        p = self.opened(self.start())
        before = self.state.read_text()
        second = self.start()
        self.ends(second, code=3, within=5)
        self.assertEqual(self.state.read_text(), before)
        self.assertEqual(len(self.rules()), 1)
        self.assertEqual(len([c for c in self.log() if "rich-rule" in c]), 1)
        p.stdin.close()
        self.ends(p)
        self.closed()

    def test_after_kill_9_the_next_call_cleans_up_and_works_at_once(self):
        p = self.opened(self.start())
        time.sleep(0.5)  # the reader child is running now and outlives its parent
        p.kill()
        p.wait()
        self.assertTrue(self.state.exists())
        t = time.monotonic()
        args = self.accepting(port="50000")
        n = self.opened(self.start(args))
        self.assertLess(time.monotonic() - t, 3)
        self.assertEqual(self.rules(), [f"--zone={ZONE} {rich(port='50000')}"])
        self.assertIn(f"--zone={ZONE} --remove-rich-rule={rich()}", self.log())
        n.stdin.close()
        self.ends(n)
        self.closed()
        p.stdin.close()

    def test_a_bad_state_file_is_dropped_without_touching_the_firewall(self):
        self.run_dir.mkdir()
        bad = ("", "junk\n", f"{ZONE} {ADDRESS} {PORT} 5\n", f"{ZONE} {ADDRESS} {PORT} 5 6\n", f"public {ADDRESS} {PORT} 5 6 7\n", f"{ZONE} 1.2.3 {PORT} 5 6 7\n",
               f"{ZONE} {ADDRESS} 22 5 6 7\n", f"{ZONE} {ADDRESS} {PORT} x 6 7\n", f"{ZONE} {ADDRESS} {PORT} 5 6 7 more\n",
               f"{ZONE} {ADDRESS} {PORT} 5 6 7\nsecond line\n", f" {ZONE} {ADDRESS} {PORT} 5 6 7\n",
               f'{ZONE} {ADDRESS}" {PORT} 5 6 7\n')
        for text in bad:
            self.state.write_text(text)
            (self.dir / "log").unlink(missing_ok=True)
            p = self.opened(self.start())
            self.assertEqual([c for c in self.log() if "--remove-" in c], [], repr(text))
            p.stdin.close()
            self.ends(p)
            self.closed()

    # --- refusals

    def test_needs_root_outside_tests(self):
        if os.geteuid() == 0:
            self.skipTest("running as root")
        p = self.start(test=False)
        self.ends(p, code=77, within=5)
        self.assertEqual(self.log(), [])

    def test_refuses_a_missing_uid(self):
        self.refused(self.accepting(field6="uid:"), uid=None)

    def test_refuses_a_uid_that_is_not_a_number(self):
        for bad in ("", "abc", "1000x", "-1"):
            self.refused(self.accepting(field6=f"uid:{bad}"), uid=bad)

    def test_refuses_uid_0(self):
        self.refused(self.accepting(field6="uid:0"), uid="0")

    def test_refuses_bad_interface_names(self):
        for bad in ("eth0;id", "$(id)", "a/b", "e%0", "a" * 16, "wl*", "a|b", ""):
            self.refused(self.accepting(iface=bad))

    def test_accepts_a_15_character_interface_name(self):
        p = self.opened(self.start(self.accepting(iface="enp0s31f6.100-a")))
        p.stdin.close()
        self.ends(p)

    def test_refuses_loopback_interface(self):
        self.refused(self.accepting(iface="lo"))

    def test_refuses_addresses_that_are_not_a_strict_dotted_quad(self):
        for bad in ("192.0.2", "192.0.2.1.2", "192.0.2.256", "192.0.02.120", "192.0.2.0120",
                    "0300.0.2.1", "192..0.2.1", ".192.0.2.1", "192.0.2.1.", "fe80::1", "host",
                    "192.0.2.120/24", "1.2.3.4;id", "$(id)", "1.2.3.*"):
            self.refused(self.accepting(address=bad))
        self.refused(("wlan0", "", PORT))

    def test_refuses_the_zero_address(self):
        self.refused(self.accepting(address="0.0.0.0"))

    def test_refuses_loopback_addresses(self):
        for bad in ("127.0.0.1", "127.1.2.3"):
            self.refused(self.accepting(address=bad))

    def test_refuses_multicast_addresses(self):
        for bad in ("224.0.0.1", "239.255.255.250", "255.255.255.255"):
            self.refused(self.accepting(address=bad))

    def test_refuses_an_address_that_is_not_on_the_interface(self):
        args = self.accepting()
        for other in ("192.0.2.12", "192.0.2.1200", "10.0.0.1"):
            self.put("addr", other)
            self.refused(args)

    def test_refuses_ports_outside_the_range(self):
        for bad in ("22", "80", "32767", "61000", "65535", "142167", "9" * 30):
            self.refused(self.accepting(port=bad))

    def test_refuses_ports_that_are_not_plain_digits(self):
        for bad in ("040000", "+40000", "40000-40001", "40000/tcp", "40000;id", "0x9c40", " 40000", "$(id)"):
            self.refused((IFACE, ADDRESS, bad) if " " in bad else self.accepting(port=bad))
        self.refused((IFACE, ADDRESS, ""))

    def test_refuses_other_zones(self):
        args = self.accepting()
        for zone in ("public", "trusted", "FedoraWorkstation", "nizho-home2", ""):
            self.put("zone", zone)
            self.refused(args)

    def test_refuses_when_nobody_listens(self):
        for text in ("", line(f"{ADDRESS}%{IFACE}:{PORT}0"), line(f"0.0.0.0%{IFACE}:{PORT}"),
                     line(f"{ADDRESS}%eth0:{PORT}")):
            self.listen(text)
            self.refused()

    def test_refuses_another_users_socket(self):
        for field6 in ("uid:1001", "uid:10000", "uid:100"):
            self.listen(line(f"{ADDRESS}%{IFACE}:{PORT}", field6))
            self.refused()

    def test_refuses_roots_socket(self):
        self.listen(line(f"{ADDRESS}%{IFACE}:{PORT}", field6=None))
        self.refused()

    def test_refuses_a_socket_not_bound_to_the_interface(self):
        self.listen(line(f"{ADDRESS}:{PORT}"))
        self.refused()

    def test_the_cgroup_path_cannot_stand_in_for_the_owner(self):
        at = f"{ADDRESS}%{IFACE}:{PORT}"
        for field6 in (None, "uid:1001"):
            self.listen(line(at, field6, cgroup=f"/user.slice/x uid:{UID} y"))
            self.refused()
        self.listen(line("10.9.9.9:1", cgroup=f"/x {at} uid:{UID}"))
        self.refused()

    def test_refuses_wrong_argument_count(self):
        self.accepting()
        for args in ((), (IFACE,), (IFACE, ADDRESS), (IFACE, ADDRESS, PORT, "x")):
            self.refused(args)

    # --- hearing a phone answer a Quick Share code

    def hearing(self, zone="nizho-home", local=f"{GROUP}%{IFACE}:{MDNS}", field6=f"uid:{UID}"):
        self.put("zone", zone)
        self.listen("")
        # Another program hears the same group on every card, as avahi does.
        self.put("udp", line(f"0.0.0.0:{MDNS}", "uid:70") + line(local, field6))
        return (IFACE, GROUP, MDNS)

    def test_the_group_is_opened_at_home_for_eleven_minutes(self):
        p = self.opened(self.start(self.hearing()))
        self.assertEqual(self.log(), [f"--get-zone-of-interface={IFACE}",
                                      f"--zone=nizho-home --add-rich-rule={GROUP_RULE} --timeout=660"])
        started = Path(f"/proc/{p.pid}/stat").read_text().rsplit(")", 1)[1].split()[19]
        self.assertEqual(self.state.read_text(), f"nizho-home {GROUP} {MDNS} 1660 {p.pid} {started}\n")
        time.sleep(11)
        self.assertIsNone(p.poll(), "one round later it is still open")
        p.stdin.close()
        self.ends(p, within=3)
        self.closed()

    def test_the_group_is_closed_at_its_own_end_time(self):
        p = self.opened(self.start(self.hearing()))
        self.put("uptime", "1655.00 4000.00\n")
        self.ends(p, within=13)
        self.closed()

    def test_the_group_is_never_opened_outside_home_networks(self):
        for zone in ("nizho", "nm-shared", "public", ""):
            self.refused(self.hearing(zone))

    def test_the_group_is_closed_when_the_network_is_home_no_longer(self):
        p = self.opened(self.start(self.hearing()))
        self.put("zone", "nizho")
        self.ends(p, within=13)
        self.closed()

    def test_the_group_needs_the_callers_own_socket_on_that_card(self):
        for how in ({"local": f"{GROUP}:{MDNS}"}, {"local": f"{GROUP}%eth0:{MDNS}"}, {"local": f"{ADDRESS}%{IFACE}:{MDNS}"},
                    {"field6": "uid:1001"}, {"field6": None}):
            self.refused(self.hearing(**how))
        args = self.hearing()
        self.put("udp", "")
        self.refused(args)
        self.listen(line(f"{GROUP}%{IFACE}:{MDNS}"))
        self.refused(args)  # a TCP socket is not one

    def test_the_group_is_closed_when_its_socket_is(self):
        p = self.opened(self.start(self.hearing()))
        self.put("udp", "")
        self.ends(p, within=13)
        self.closed()

    def test_an_image_without_quick_share_never_opens_the_group(self):
        (self.dir / "quick").unlink()
        self.refused(self.hearing())
        p = self.opened(self.start(self.accepting()))
        p.stdin.close()
        self.ends(p)

    def test_no_other_group_and_no_other_port_of_it(self):
        for address, port in ((GROUP, PORT), (GROUP, "5354"), ("224.0.0.252", MDNS), (ADDRESS, MDNS), ("239.255.255.250", "1900")):
            self.hearing(local=f"{address}%{IFACE}:{port}")
            self.listen(line(f"{address}%{IFACE}:{port}"))
            self.refused((IFACE, address, port))

    def test_one_opening_at_a_time_and_a_killed_one_is_cleaned_up(self):
        p = self.opened(self.start(self.hearing()))
        args = (IFACE, ADDRESS, PORT)
        self.listen(line(f"{ADDRESS}%{IFACE}:{PORT}"))
        self.ends(self.start(args), code=3, within=5)
        p.kill()
        p.wait()
        n = self.opened(self.start(args))
        self.assertEqual(self.rules(), [f"--zone=nizho-home {rich()}"])
        n.stdin.close()
        self.ends(n)
        self.closed()
        p.stdin.close()

    def test_a_state_file_that_names_the_group_elsewhere_is_dropped(self):
        self.run_dir.mkdir()
        for text in (f"nizho {GROUP} {MDNS} 5 6 7\n", f"nizho-home {GROUP} {PORT} 5 6 7\n"):
            self.state.write_text(text)
            (self.dir / "log").unlink(missing_ok=True)
            p = self.opened(self.start())
            self.assertEqual([c for c in self.log() if "--remove-" in c], [], repr(text))
            p.stdin.close()
            self.ends(p)
            self.closed()

    # --- the files themselves

    def test_policy(self):
        action = ET.parse(POLICY).getroot().find("action")
        self.assertEqual(action.get("id"), "org.nizho.send-port")
        self.assertEqual({d.tag: d.text for d in action.find("defaults")},
                         {"allow_any": "no", "allow_inactive": "no", "allow_active": "yes"})
        self.assertEqual({a.get("key"): a.text for a in action.findall("annotate")},
                         {"org.freedesktop.policykit.exec.path": "/usr/libexec/nizho-send-port"})

    def test_nothing_permanent_in_the_source(self):
        self.assertNotIn("--permanent", HELPER.read_text())


def leftovers():
    found = []
    for proc in Path("/proc").iterdir():
        if proc.name.isdigit() and int(proc.name) != os.getpid():
            try:
                if MARK.encode() in (proc / "environ").read_bytes().split(b"\0"):
                    found.append((proc.name, (proc / "cmdline").read_bytes().replace(b"\0", b" ").decode()))
            except OSError:
                pass
    return found


def main():
    # A shell's background job starts with SIGINT ignored, and sh cannot trap a signal it was started ignoring.
    signal.signal(signal.SIGINT, signal.default_int_handler)
    started = time.monotonic()
    cases = list(unittest.defaultTestLoader.loadTestsFromTestCase(SendPort))

    def run(case):
        result = unittest.TestResult()
        case.run(result)
        return case, result

    bad = 0
    with ThreadPoolExecutor(len(cases)) as pool:
        for case, result in pool.map(run, cases):
            problems = result.failures + result.errors
            bad += bool(problems)
            word = "FAIL" if problems else "skip" if result.skipped else "ok"
            print(f"{word:4} {case.id().rsplit('.', 1)[1]}")
            for _, trace in problems:
                print(trace)

    def check(ok, text):
        nonlocal bad
        print(f"{'ok' if ok else 'FAIL':4} {text}")
        bad += not ok

    check(CALLS and not any("--permanent" in c for c in CALLS), f"no --permanent in {len(CALLS)} firewall-cmd calls")
    left = leftovers()
    check(not left, f"no process left behind {left or ''}")
    print(f"\n{len(cases)} cases, {bad} failed, {time.monotonic() - started:.1f} s")
    return 1 if bad else 0


if __name__ == "__main__":
    sys.exit(main())
