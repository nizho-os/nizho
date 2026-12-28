#!/usr/bin/env python3
"""The text parsing of the VM test scripts, on saved and made-up output (no VM, no root)."""
import re
import subprocess
import tempfile
import unittest
from pathlib import Path

SCRIPTS = Path(__file__).resolve().parent


def functions(script, *names):
    """The named shell functions as they stand in a script."""
    text = (SCRIPTS / script).read_text()
    found = []
    for name in names:
        head = rf"^{name}\(\) *\{{"
        match = re.search(head + r"[^\n]*\}[ \t]*(#[^\n]*)?$", text, re.M) or re.search(head + r".*?^\}", text, re.M | re.S)
        assert match, f"{script}: no function {name}"
        found.append(match.group(0))
    return "\n".join(found)


def bash(source):
    return subprocess.run(["bash", "-c", "set -u\n" + source], capture_output=True, text=True)


# IPv4 as saved from a VM on 24 December; DHCPv6 lines in the form tcpdump 4.99 prints them.
ASKED = """03:20:35.485438 enp0s4 Out IP (tos 0x0) 0.0.0.0.bootpc > 255.255.255.255.bootps: BOOTP/DHCP, Request
\t    DHCP-Message (53), length 1: Request
\t    Client-ID (61), length 7: ether 3e:6f:75:ee:bd:bc
\t    Parameter-Request (55), length 17:
\t      Subnet-Mask (1), Time-Zone (2), Domain-Name-Server (6), Hostname (12)
\t      Hostname (12), FQDN (81), BR (28), Classless-Static-Route (121)
"""
V6 = "IP6 fe80::1.546 > ff02::1:2.547: dhcp6 solicit (xid=1 (client-ID hwaddr type 1 3e6f75eebdbc) (option-request DNS-server Client-FQDN) (elapsed-time 0))\n"
UUID = "IP6 fe80::1.546 > ff02::1:2.547: dhcp6 solicit (xid=1 (client-ID uuid 00112233445566778899aabbccddeeff) (elapsed-time 0))\n"


class Dhcp(unittest.TestCase):
    def run_on(self, capture, command):
        with tempfile.TemporaryDirectory() as tmp:
            Path(tmp, "nzh-id-cap-t.txt").write_text(capture)
            code = functions("vm-test-dhcp-id.sh", "duids", "names_sent", "machine_id", "cap_why")
            return bash(code.replace("/run/", tmp + "/") + "\n" + command)

    def test_the_ipv4_option_is_not_a_second_identifier(self):
        self.assertEqual(self.run_on(ASKED + V6, "duids t").stdout, "client-ID hwaddr type 1 3e6f75eebdbc\n")

    def test_a_name_that_is_only_asked_for_is_not_sent(self):
        self.assertNotEqual(self.run_on(ASKED + V6, "names_sent t").returncode, 0)

    def test_a_name_that_is_sent_is_found(self):
        for line in ('\t    Hostname (12), length 5: "nizho"\n', '\t    FQDN (81), length 8: "nizho"\n',
                     "dhcp6 request (xid=2 (Client-FQDN) (elapsed-time 0))\n"):
            with self.subTest(line=line):
                self.assertEqual(self.run_on(ASKED + V6 + line, "names_sent t").returncode, 0)

    def test_the_machine_id_form_is_found(self):
        self.assertEqual(self.run_on(UUID, "machine_id t").returncode, 0)
        self.assertNotEqual(self.run_on(V6, "machine_id t").returncode, 0)

    def test_a_capture_without_a_listening_tcpdump_is_refused(self):
        self.assertIn("empty", self.run_on("", "cap_why t").stdout)
        self.assertIn("did not start", self.run_on("tcpdump: permission denied\n", "cap_why t").stdout)
        self.assertEqual(self.run_on("tcpdump: listening on x, link-type EN10MB\n", "cap_why t").stdout, "")


class VpnCapture(unittest.TestCase):
    LISTENING = "tcpdump: listening on enp0s4, link-type EN10MB (Ethernet)\n"
    MARK = "10:00:00.1 IP 10.0.2.15.40000 > 192.0.2.53.9: UDP, length 4\n"

    def why(self, capture):
        with tempfile.TemporaryDirectory() as tmp:
            Path(tmp, "cap").write_text(capture)
            return bash("MARK=192.0.2.53\n" + functions("vm-test-vpn-dns.sh", "cap_why") + f"\ncap_why '{tmp}/cap'").stdout

    def test_only_a_capture_with_both_markers_is_used(self):
        self.assertIn("empty", self.why(""))
        self.assertIn("did not start", self.why("tcpdump: enp9: No such device exists\n"))
        self.assertIn("marker", self.why(self.LISTENING))
        self.assertIn("marker", self.why(self.LISTENING + self.MARK))
        self.assertEqual(self.why(self.LISTENING + self.MARK + self.MARK), "")

    def test_a_check_on_an_unusable_capture_fails(self):
        stubs = 'fail() { echo "FAIL $*"; }\ncheck() { echo CHECKED; }\n'
        code = stubs + functions("vm-test-vpn-dns.sh", "packet_check")
        self.assertIn("FAIL x no usable capture: nothing", bash(code + "\nCAP_WHY=nothing; packet_check x true").stdout)
        self.assertEqual(bash(code + "\nCAP_WHY=; packet_check x true").stdout, "CHECKED\n")


class OwnDns(unittest.TestCase):
    CAPTURE = VpnCapture.LISTENING + VpnCapture.MARK + "".join(f"10:00:01 IP 10.0.2.15.40000 > {line}\n" for line in (
        "10.0.2.53.53: 1+ [1au] A? n1-ab12cd34.example.net. (50)", "10.0.2.53.53: 2+ [1au] A? n1-ab12cd34.example.net. (50)",
        "10.0.2.53.53: 3+ A? n2-ab12cd34.example.net. (39)", "10.0.2.53.53: 4+ A? example.org. (29)",
        "10.0.2.3.53: 5+ A? n3-ab12cd34.example.net. (39)", "9.9.9.9.853: Flags [S], seq 1")) + (
        "10:00:01 IP6 fd00::2.4000 > fd00::1.53: 6+ A? x. (19)\n10:00:02 IP 10.0.2.53.53 > 10.0.2.15.40000: 1 1/0/0 A 10.66.66.66 (60)\n")

    def on_capture(self, command):
        with tempfile.TemporaryDirectory() as tmp:
            Path(tmp, "cap").write_text(self.CAPTURE)
            code = f"PEER=10.0.2.53; MARK=192.0.2.53; RUN=ab12cd34; CAP='{tmp}/cap'\n"
            return bash(code + functions("vm-test-own-dns.sh", "count_packets", "names_asked", "cap_why") + "\n" + command).stdout.split()

    def test_questions_are_counted_by_where_they_go(self):
        self.assertEqual(self.on_capture('count_packets; echo "$USUAL $OWN $PLAIN"'), ["1", "4", "6"])
        # Each name once, however often it was asked, and only at the own server.
        self.assertEqual(self.on_capture("names_asked"), ["2"])
        self.assertIn("marker", self.on_capture('cap_why "$CAP"'))

    def test_the_entry_of_one_network_is_read(self):
        answer = '{"type":"aa{ss}","data":[{"id":"dns","dev":"enp1s0","test":"failed"},{"id":"dns","dev":"wlan0","test":""},{"id":"dns"}]}'
        code = functions("vm-test-own-dns.sh", "entry_field")
        for args, want in (("enp1s0 test", "failed\n"), ("wlan0 test", "\n"), ("eth9 test", ""), ("enp1s0 other", "\n")):
            self.assertEqual(bash(f"{code}\necho '{answer}' | entry_field {args}").stdout, want, args)
        self.assertEqual(bash(f"{code}\necho nonsense | entry_field enp1s0 test").stdout, "")


class Coredump(unittest.TestCase):
    def run_with(self, entry, command):
        stub = f"journalctl() {{ printf '%s' '{entry}'; }}\n"
        return bash(stub + functions("vm-test-coredump.sh", "dump_entry", "has_entry", "cut_off") + "\n" + command).returncode

    def test_the_field_in_the_entry_says_that_a_dump_was_cut_off(self):
        # The fields as saved from systemd 259.10: no "truncated to" message.
        self.assertEqual(self.run_with("COREDUMP_PID=4297\nCOREDUMP_TRUNCATED=1\n", "cut_off 4297"), 0)
        self.assertNotEqual(self.run_with("COREDUMP_PID=4200\n", "cut_off 4200"), 0)
        self.assertEqual(self.run_with("COREDUMP_PID=4200\n", "has_entry 4200"), 0)
        self.assertNotEqual(self.run_with("", "has_entry 4200"), 0)


class Firefox(unittest.TestCase):
    VM = SCRIPTS / "vm-test-firefox.sh"
    WRAPPER = SCRIPTS.parent / "system" / "nizho-firefox"

    def test_the_first_sentence_of_the_window_is_found(self):
        code = functions(self.VM.name, "first_sentence")
        for window in ("kdialog\n--title\nFirefox\n--sorry\n<b>It can\u2019t open.</b><br><br>More &amp; more.\n",
                       "kdialog\n--sorry\n<b>It can\u2019t open.</b>\n"):
            with self.subTest(window=window):
                self.assertEqual(bash(code + f"\nprintf %s '{window}' | first_sentence").stdout, "It can\u2019t open.\n")

    def test_the_words_it_waits_for_are_the_ones_firefox_shows(self):
        script, wrapper = self.VM.read_text(), self.WRAPPER.read_text()
        cases = re.findall(r"""refused "[^"]+" '([^']+)' '([^']+)'""", script)
        self.assertGreater(len(cases), 7)
        for code, sentence in cases:
            self.assertIn(f"cant_open '{code}' '{sentence}'", wrapper)
        for sentence in re.findall(r"""window "[^"$]+" '([^']+)'""", script):
            self.assertIn(f"head='{sentence}'", wrapper)

    def dns_parts(self, prefs_before):
        """dns-before and dns-after against a made-up profile; the resolver sees a name only while Firefox's own DNS is off."""
        with tempfile.TemporaryDirectory() as tmp:
            prefs = Path(tmp) / "prefs.js"
            prefs.write_text(prefs_before)
            stub = f'''KEEP="{tmp}/keep"; WHO=tester; PASSN=0; FAILN=0; SKIPN=0
as_user() {{ :; }}; dns_ready() {{ :; }}; bootc() {{ :; }}; prefs_file() {{ echo "{prefs}"; }}
at_resolver() {{ ! grep -q '"network.trr.mode", [23]' "{prefs}"; }}
'''
            code = stub + functions(self.VM.name, "say", "pass", "fail", "skip", "info", "head_", "check", "part_dns_before", "part_dns_after")
            first = bash(code + "\npart_dns_before; echo \"failed $FAILN\"")
            chosen = prefs.read_text()
            second = bash(code + "\npart_dns_after; echo \"failed $FAILN\"")
            return first.stdout + first.stderr + second.stdout + second.stderr, chosen, prefs.read_text(), (Path(tmp) / "keep").exists()

    def test_the_dns_parts_put_back_what_the_profile_had(self):
        other = 'user_pref("browser.startup.page", 3);\n'
        own = ('user_pref("network.trr.custom_uri", "https://dns.example/dns-query");\nuser_pref("network.trr.excluded-domains", "home.arpa");\n'
               'user_pref("doh-rollout.disable-heuristics", true);\n')
        for name, before in (("nothing chosen", other), ("off, with a provider and names of the person's own", own + other)):
            with self.subTest(name):
                out, chosen, after, kept = self.dns_parts(before)
                self.assertIn('user_pref("network.trr.mode", 3);', chosen)
                self.assertNotIn("custom_uri", chosen)
                self.assertEqual(sorted(after.splitlines()), sorted(before.splitlines()), out)
                self.assertFalse(kept)
                self.assertEqual((out.count("failed 0"), out.count("FAIL"), out.count("PASS")), (2, 0, 6), out)

    def test_a_profile_that_uses_its_own_dns_already_is_left_alone(self):
        before = 'user_pref("network.trr.mode", 2);\nuser_pref("network.trr.uri", "https://dns.example/dns-query");\n'
        out, chosen, after, kept = self.dns_parts(before)
        self.assertEqual((chosen, after, kept), (before, before, False), out)
        self.assertEqual((out.count("FAIL"), out.count("PASS")), (0, 0), out)
        self.assertIn("SKIP  dns-before was not run", out)

    def test_each_part_exists(self):
        script = self.VM.read_text()
        parts = re.search(r'case "\$part" in (\S+)\)', script).group(1).split("|")
        self.assertEqual({p.replace("-", "_") for p in parts}, set(re.findall(r"^part_(\w+)\(\)", script, re.M)))
        for part in parts:
            self.assertRegex(script, rf"(?m)^#   .*\b{part}\b")


if __name__ == "__main__":
    unittest.main()
