#!/usr/bin/env python3
"""The NetworkManager default that ties the DHCPv6 identifier to the card's current address.

    python3 -I scripts/test-dhcp6-id.py

It checks the shipped file, that the image installs and verifies it, the threat model's wording, and
(where NetworkManager is installed) that NetworkManager reads the values from a folder of this test's
own; the running NetworkManager and this computer's network are not touched. What "ll" and "mac" do
was read in NetworkManager 1.56.1's source; the lines are quoted in the file.

What only a booted image can show is the request on the wire. In the VM, as root, on a network that
offers DHCPv6 (if `grep -c . /run/dhcp6.txt` stays 0, write "not tested"):

    DEV=enp1s0; CON=$(nmcli -g GENERAL.CONNECTION device show "$DEV")
    for n in 1 2; do
      timeout 30 tcpdump -lni "$DEV" -vvv 'udp dst port 547' 2>/dev/null | grep -io 'client-id[^)]*)' | sort -u > /run/dhcp6-$n.txt &
      sleep 2; nmcli connection up "$CON" >/dev/null; wait
      echo "card address: $(cat /sys/class/net/$DEV/address)  sent: $(cat /run/dhcp6-$n.txt)"
    done

Pass: each line shows `hwaddr type 1` followed by the card address of that moment (tcpdump prints it
without colons). On a cable the two lines are equal, and usually equal on another cable network too:
the image keeps one made-up address per saved cable connection. On Wi-Fi they are equal for networks
with the same name and differ for a network with another name. Fail: `type 4` (a DUID-UUID, the machine-ID form), or a value that is not the card
address of that moment. An image without this change shows the `type 4` value, the same on Wi-Fi and cable.
scripts/vm-test-dhcp-id.sh does all of this in a test VM, with a DHCPv6 server of its own.
Then that the lease still works: `ip -6 addr show dev "$DEV" scope global` has an address with a lifetime.
"""
import configparser
import shutil
import subprocess
import tempfile
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
CONF = ROOT / "system" / "NetworkManager" / "11-nizho-dhcp6-id.conf"
CONTAINERFILE = (ROOT / "Containerfile").read_text()
THREAT = (ROOT / "docs" / "THREAT-MODEL.md").read_text()
KEYS = {"ipv6.dhcp-duid": "ll", "ipv6.dhcp-iaid": "mac"}
MAC_CONF = ("[device]\nwifi.scan-rand-mac-address=yes\n\n[connection]\nwifi.cloned-mac-address=stable-ssid\n"
            "ethernet.cloned-mac-address=stable\n")


def sections(text):
    parser = configparser.ConfigParser(delimiters=("=",), comment_prefixes=("#",))
    parser.optionxform = str
    parser.read_string(text)
    return {name: dict(parser[name]) for name in parser.sections()}


class Dhcp6Identifier(unittest.TestCase):
    def test_identifier_follows_the_current_card_address_on_every_card(self):
        found = sections(CONF.read_text())
        self.assertEqual(len(found), 1)
        (name, keys), = found.items()
        self.assertRegex(name, r"^connection(-[A-Za-z0-9-]+)?$")
        self.assertEqual(keys, KEYS, "nothing else, and no match-device that would leave a card out")

    def test_not_a_value_that_is_the_same_on_every_network(self):
        keys = next(iter(sections(CONF.read_text()).values()))
        # lease: from the machine ID, one value for Wi-Fi and cable. llt: adds one timestamp kept for all
        # profiles. stable-*: not from the card address. A hex string would be one fixed value.
        self.assertNotIn(keys["ipv6.dhcp-duid"], ("lease", "llt", "stable-uuid", "stable-ll", "stable-llt"))
        self.assertNotIn(":", keys["ipv6.dhcp-duid"])
        self.assertNotIn(keys["ipv6.dhcp-iaid"], ("ifname", "perm-mac", "stable"))
        self.assertFalse(keys["ipv6.dhcp-iaid"].isdigit())

    def test_it_relies_on_the_made_up_card_addresses_the_image_sets(self):
        # "ll" is only as changeable as the card address; this is where the image makes that change.
        self.assertIn("wifi.cloned-mac-address=stable-ssid", CONTAINERFILE)
        # One made-up address per saved cable connection: every cable network sees the same one, and so
        # the same identifier. The texts say so; they would be wrong for "random".
        self.assertIn("ethernet.cloned-mac-address=stable\\n", CONTAINERFILE)

    def test_ipv4_identifier_is_left_at_its_default(self):
        for p in (ROOT / "system" / "NetworkManager").glob("*.conf"):
            self.assertNotIn("ipv4.dhcp-client-id", "\n".join(l for l in p.read_text().splitlines() if not l.startswith("#")), p)
        self.assertNotRegex(CONTAINERFILE, r"(?m)^[^#\n]*ipv4\.dhcp-client-id=")

    def test_the_image_installs_it_and_asks_networkmanager(self):
        self.assertIn("COPY system/NetworkManager/11-nizho-dhcp6-id.conf /usr/lib/NetworkManager/conf.d/11-nizho-dhcp6-id.conf\n",
                      CONTAINERFILE)
        for key, value in KEYS.items():
            self.assertIn(f"grep -qx '{key}={value}' /tmp/nm6.conf", CONTAINERFILE)
        check = CONTAINERFILE.index("/tmp/nm6.conf")
        self.assertGreater(check, CONTAINERFILE.index("\nCOPY --from=files / /"))
        self.assertIn("NetworkManager --print-config > /tmp/nm6.conf", CONTAINERFILE)

    def test_threat_model_claims_only_what_is_shown(self):
        start = THREAT.index("**Name in address requests (DHCP):**")
        text = " ".join(THREAT[start:THREAT.index("- **IPv6:**", start)].split())
        for phrase in ("On IPv4 it also carries an identifier made from that address",
                       "On IPv6 (DHCPv6) the identifier is now made from that address as well",
                       "made from this installation's machine ID, the same on every network",
                       "no capture in a booted image has been made yet",
                       "sees a new client after the update, and whenever the card's address changes",
                       "system/NetworkManager/11-nizho-dhcp6-id.conf",
                       "networks with the same Wi-Fi name see the same one each time, networks with another name a different one",
                       "Cable networks usually all see the same one, because there is usually one saved cable connection",
                       "On a network set to the real address, the identifier is made from the real address too"):
            self.assertIn(phrase, text)
        for wrong in ("new one at each connection", "on a cable every time", "networks all see the same one, as",
                      "another Wi-Fi network a different one", "a new client once"):
            self.assertNotIn(wrong, text)
            self.assertNotIn(wrong, " ".join(CONF.read_text().replace("#", " ").split()))
        self.assertNotIn("which is the same on every network. nizhod", text, "the sentence from before this change is gone")
        for word in ("anonymous", "cannot be tracked", "cannot be recognised", "cannot be identified", "untraceable", "secure"):
            self.assertNotIn(word, text.lower())

    def test_the_file_quotes_its_source_and_says_what_changes(self):
        text = CONF.read_text()
        for phrase in ("nm_utils_generate_duid_from_machine_id", "nm_utils_generate_duid_ll", "nmp_link_address_get_as_bytes",
                       "nm_utils_dhcp_client_id_mac", "1.56.1", "keeps its own value",
                       "cable networks usually all see the same one", "A DHCPv6 server further away learns the card address"):
            self.assertIn(phrase, text)

    @unittest.skipUnless(shutil.which("NetworkManager"), "NetworkManager is not installed here")
    def test_networkmanager_reads_the_values(self):
        with tempfile.TemporaryDirectory(prefix="nizho-nm-conf-") as tmp:
            d = Path(tmp)
            (d / "conf.d").mkdir()
            (d / "empty").mkdir()
            (d / "main.conf").write_text("")
            for conf in (ROOT / "system" / "NetworkManager").glob("*.conf"):
                shutil.copy(conf, d / "conf.d" / conf.name)
            (d / "conf.d" / "00-nizho-mac-random.conf").write_text(MAC_CONF)
            r = subprocess.run(["NetworkManager", "--print-config", "--config", str(d / "main.conf"),
                                "--config-dir", str(d / "conf.d"), "--system-config-dir", str(d / "empty"),
                                "--intern-config", str(d / "intern")], capture_output=True, text=True, timeout=30)
            self.assertEqual(r.returncode, 0, r.stderr)
            lines = r.stdout.splitlines()
            for key, value in KEYS.items():
                self.assertIn(f"{key}={value}", lines)
            for kept in ("ipv4.dhcp-send-hostname=0", "ipv6.dhcp-send-hostname=0", "wifi.cloned-mac-address=stable-ssid"):
                self.assertIn(kept, lines, "the other defaults are still read")

    @unittest.skipUnless(shutil.which("nmcli"), "nmcli is not installed here")
    def test_both_values_are_ones_networkmanager_accepts_in_a_profile(self):
        # --offline writes a profile to standard output and talks to nothing.
        r = subprocess.run(["nmcli", "--offline", "connection", "add", "type", "ethernet", "con-name", "x",
                            "ipv6.dhcp-duid", KEYS["ipv6.dhcp-duid"], "ipv6.dhcp-iaid", KEYS["ipv6.dhcp-iaid"]],
                           capture_output=True, text=True, timeout=30, env={"PATH": "/usr/bin:/bin", "LC_ALL": "C"})
        self.assertEqual(r.returncode, 0, r.stderr)
        self.assertIn("dhcp-duid=ll", r.stdout)
        self.assertIn("dhcp-iaid=mac", r.stdout)
        bad = subprocess.run(["nmcli", "--offline", "connection", "add", "type", "ethernet", "con-name", "x",
                              "ipv6.dhcp-duid", "no-such-form"], capture_output=True, text=True, timeout=30,
                             env={"PATH": "/usr/bin:/bin", "LC_ALL": "C"})
        self.assertNotEqual(bad.returncode, 0, "so the check above would notice a value NetworkManager refuses")


if __name__ == "__main__":
    unittest.main(verbosity=1)
