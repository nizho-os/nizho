#!/usr/bin/env python3
"""The NetworkManager default that keeps the computer's name out of DHCP requests.

    python3 -I scripts/test-dhcp-hostname.py

It checks the shipped file, that the image installs and verifies it, and (where NetworkManager is
installed) that NetworkManager itself reads the two values from a folder of this test's own; the
running NetworkManager and this computer's network are not touched.

Which key NetworkManager looks up, and that it applies to saved profiles too, was read in the source
of 1.56.1 (the version in the image): _prop_get_ipvx_dhcp_send_hostname in src/core/devices/nm-device.c.

What only a booted image can show is the request on the wire. In the VM, as root, with a cable
connection named in CON (see `nmcli -g NAME connection show --active`):

    CON="Wired connection 1"
    timeout 45 tcpdump -lni any -vvv 'udp dst port 67 or udp dst port 547' > /run/dhcp.txt 2>/dev/null &
    sleep 2; nmcli connection up "$CON"; wait
    grep -ciE 'discover|request|solicit' /run/dhcp.txt          # more than 0: requests were captured
    grep -iE 'hostname|fqdn' /run/dhcp.txt && echo "NAME SENT" || echo "no name in the requests"

Before the change the same capture shows `Hostname (12)` with the computer's name
(audit-23dec/s2-dhcp-name.txt). Then the other way round, to prove the capture would see it:

    nmcli connection modify "$CON" ipv4.dhcp-send-hostname-v2 yes && nmcli connection up "$CON"   # expect NAME SENT
    nmcli connection modify "$CON" ipv4.dhcp-send-hostname-v2 default

(The switch has that name in NetworkManager 1.56; a later version may call it ipv4.dhcp-send-hostname.)
Do the capture on a cable and on Wi-Fi, for a profile saved before the update and for a new one. For
IPv6 the VM's network must really offer DHCPv6 (port 547 in the capture); otherwise write "not tested".
"""
import configparser
import shutil
import subprocess
import tempfile
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
CONF = ROOT / "system" / "NetworkManager" / "10-nizho-no-dhcp-hostname.conf"
CONTAINERFILE = (ROOT / "Containerfile").read_text()
THREAT = (ROOT / "docs" / "THREAT-MODEL.md").read_text()
KEYS = {"ipv4.dhcp-send-hostname": "0", "ipv6.dhcp-send-hostname": "0"}


def sections(text):
    parser = configparser.ConfigParser(delimiters=("=",), comment_prefixes=("#",))
    parser.optionxform = str
    parser.read_string(text)
    return {name: dict(parser[name]) for name in parser.sections()}


class NoNameInDhcp(unittest.TestCase):
    def test_both_families_for_every_card_and_network(self):
        found = sections(CONF.read_text())
        self.assertEqual(len(found), 1)
        (name, keys), = found.items()
        self.assertRegex(name, r"^connection(-[A-Za-z0-9-]+)?$", "a [connection] section sets defaults for profiles")
        self.assertEqual(keys, KEYS, "nothing else, and no match-device that would leave a card out")

    def test_it_is_the_key_for_profiles_that_say_nothing(self):
        text = CONF.read_text()
        # The names NetworkManager 1.56 looks up; "-v2" and "-deprecated" are profile properties, not defaults.
        for wrong in ("dhcp-send-hostname-v2=", "dhcp-send-hostname-deprecated="):
            self.assertNotIn("\n" + "ipv4." + wrong, text)
            self.assertNotIn("\n" + "ipv6." + wrong, text)

    def test_the_image_installs_it_and_asks_networkmanager(self):
        self.assertIn("COPY system/NetworkManager/10-nizho-no-dhcp-hostname.conf "
                      "/usr/lib/NetworkManager/conf.d/10-nizho-no-dhcp-hostname.conf\n", CONTAINERFILE)
        self.assertIn("NetworkManager --print-config", CONTAINERFILE)
        for key in KEYS:
            self.assertIn(f"grep -qx '{key}=0' /tmp/nm.conf", CONTAINERFILE)
        self.assertGreater(CONTAINERFILE.index("NetworkManager --print-config"), CONTAINERFILE.index("\nCOPY --from=files / /"))

    def test_nothing_else_in_the_image_turns_it_back_on(self):
        for line in CONTAINERFILE.splitlines():
            if "dhcp-send-hostname" in line and "grep" not in line:
                self.fail(f"another place sets it: {line.strip()[:120]}")
        others = [p for p in (ROOT / "system").rglob("*") if p.is_file() and p != CONF and p.stat().st_size < 1 << 20]
        for p in others:
            try:
                self.assertNotIn("dhcp-send-hostname", p.read_text(), p)
            except UnicodeDecodeError:
                pass

    def test_threat_model_says_what_is_true_and_what_it_costs(self):
        start = THREAT.index("**Name in address requests (DHCP):**")
        text = " ".join(THREAT[start:THREAT.index("- **IPv6:**", start)].split())
        for phrase in ("not to send the computer's name", "IPv4 and IPv6", "every saved network and every new one",
                       "cannot find it by name", "still gets it", "network card's address", "often others on the same network",
                       "On IPv4 it also carries an identifier made from that address",
                       "showed no name in the IPv4 request", "For IPv6 no capture has been checked for the name"):
            self.assertIn(phrase, text)
        for word in ("anonymous", "cannot be tracked", "cannot be identified", "untraceable", "secure"):
            self.assertNotIn(word, text.lower())

    @unittest.skipUnless(shutil.which("NetworkManager"), "NetworkManager is not installed here")
    def test_networkmanager_reads_both_values(self):
        with tempfile.TemporaryDirectory(prefix="nizho-nm-conf-") as tmp:
            d = Path(tmp)
            (d / "conf.d").mkdir()
            (d / "empty").mkdir()
            (d / "main.conf").write_text("")
            shutil.copy(CONF, d / "conf.d" / CONF.name)
            # The image's other file with a [connection] section: the two must not get in each other's way.
            (d / "conf.d" / "00-nizho-mac-random.conf").write_text(
                "[device]\nwifi.scan-rand-mac-address=yes\n\n[connection]\nwifi.cloned-mac-address=stable-ssid\n"
                "ethernet.cloned-mac-address=stable\n")
            r = subprocess.run(["NetworkManager", "--print-config", "--config", str(d / "main.conf"),
                                "--config-dir", str(d / "conf.d"), "--system-config-dir", str(d / "empty"),
                                "--intern-config", str(d / "intern")], capture_output=True, text=True, timeout=30)
            self.assertEqual(r.returncode, 0, r.stderr)
            lines = r.stdout.splitlines()
            for key, value in KEYS.items():
                self.assertIn(f"{key}={value}", lines)
            self.assertIn("wifi.cloned-mac-address=stable-ssid", lines)
            self.assertNotIn("unknown", (r.stdout + r.stderr).lower())


if __name__ == "__main__":
    unittest.main(verbosity=1)
