#!/usr/bin/env python3
"""The dispatcher script that asks nizhod for a DNS check, against stand-ins; no real bus and no NetworkManager.

    python3 -I scripts/test-dns-recheck.py

That an ordinary user is refused, by the shipped bus policy and by nizhod itself, is tested on a private bus in
nizhod/src/ipc/authorization.rs (only_root_can_ask_for_a_recheck). Here the policy file is only read.
"""
import os
import re
import subprocess
import tempfile
import time
import unittest
import xml.etree.ElementTree as ET
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
SCRIPT = ROOT / "system/NetworkManager/70-nizho-recheck"
CALL = "--system --auto-start=no --timeout=5 call org.nizho.nizhod /org/nizho/nizhod org.nizho.nizhod Recheck"


class Recheck(unittest.TestCase):
    def setUp(self):
        self._tmp = tempfile.TemporaryDirectory(prefix="nizho-recheck-")
        self.dir = Path(self._tmp.name)
        self.fake("busctl", 'echo "$*" >> "$FAKE_DIR/calls"\necho s \\"x\\"\n')
        self.fake("systemctl", '[ "$*" = "is-active --quiet nizhod.service" ] || exit 9\nexit "${FAKE_NIZHOD:-0}"\n')

    def tearDown(self):
        self._tmp.cleanup()

    def fake(self, name, body):
        (self.dir / name).write_text("#!/bin/sh\n" + body)
        (self.dir / name).chmod(0o755)

    def run_script(self, *args, **env):
        return subprocess.run(["sh", str(SCRIPT), *args], capture_output=True, text=True, timeout=30,
                              env={"PATH": f"{self.dir}:/usr/bin:/bin", "FAKE_DIR": str(self.dir), **env})

    def calls(self):
        log = self.dir / "calls"
        return log.read_text().splitlines() if log.exists() else []

    def test_a_connection_that_comes_up_or_goes_asks(self):
        for action in ("pre-up", "pre-down", "vpn-pre-up", "dhcp4-change", "dhcp6-change",
                       "reapply", "hostname", ""):
            self.assertEqual(self.run_script("wlan0", action).returncode, 0, action)
        self.assertEqual(self.run_script().returncode, 0)
        self.assertEqual(self.run_script("lo", "up").returncode, 0)
        self.assertEqual(self.run_script("lo", "down").returncode, 0)
        self.assertEqual(self.calls(), [])
        for n, action in enumerate(("up", "down", "vpn-up", "vpn-down"), 1):
            done = self.run_script("wlan0", action)
            self.assertEqual((done.returncode, done.stdout, done.stderr), (0, "", ""))
            self.assertEqual(self.calls(), [CALL] * n, action)

    def test_a_dns_change_asks_and_names_no_card(self):
        """NetworkManager then gives the resolver what a network announced again, and the VPN's link its old setting."""
        self.assertEqual(self.run_script("", "dns-change").returncode, 0)
        self.assertEqual(self.calls(), [CALL])

    def test_the_internet_that_comes_or_goes_asks_and_names_no_card(self):
        self.assertEqual(self.run_script("", "connectivity-change", CONNECTIVITY_STATE="LIMITED").returncode, 0)
        self.assertEqual(self.calls(), [CALL])

    def test_nothing_the_network_says_is_passed_on(self):
        self.run_script("wlan0;x $(x)", "up", CONNECTION_ID="$(touch x)", IP4_DOMAINS="~. evil", DHCP4_DOMAIN_NAME="`x`")
        self.assertEqual(self.calls(), [CALL])
        code = [line for line in SCRIPT.read_text().splitlines() if not line.startswith("#")]
        self.assertEqual(re.findall(r"\$\{?\w+", "\n".join(code)), ["${2", "${1"])

    def test_no_call_and_no_noise_while_nizhod_is_not_running(self):
        done = self.run_script("wlan0", "up", FAKE_NIZHOD="3")
        self.assertEqual((done.returncode, done.stderr, self.calls()), (0, "", []))

    def test_a_nizhod_that_hangs_holds_nothing_up_for_long(self):
        self.assertIn("exec timeout 10 busctl", SCRIPT.read_text())
        self.fake("busctl", "exec sleep 60\n")
        self.fake("timeout", 'shift; exec /usr/bin/timeout 0.3 "$@"\n')
        start = time.monotonic()
        self.assertNotEqual(self.run_script("wlan0", "up").returncode, 0)
        self.assertLess(time.monotonic() - start, 10)

    def test_the_bus_policy_names_recheck_for_root_only(self):
        policies = ET.parse(ROOT / "nizhod/org.nizho.nizhod.conf").getroot().findall("policy")
        who = [tuple(p.attrib.items()) for p in policies for a in p.findall("allow") if a.get("send_member") == "Recheck"]
        self.assertEqual(who, [(("user", "root"),)])
        # Nothing for everybody that would let it through without naming it.
        for allow in (a for p in policies if p.get("context") == "default" for a in p.findall("allow")):
            if allow.get("send_destination") and allow.get("send_interface") in (None, "org.nizho.nizhod"):
                # polkit asks for an administrator password for each of these.
                self.assertIn(allow.get("send_member"), ("EnforceAll", "PutBack", "UseAgain", "Forget", "ClosePorts", "OpenPorts", "KeepOpen"))

    def test_the_image_installs_it(self):
        build = (ROOT / "Containerfile").read_text()
        folder = "/usr/lib/NetworkManager/dispatcher.d"
        self.assertIn(f"COPY system/NetworkManager/70-nizho-recheck {folder}/no-wait.d/70-nizho-recheck\n", build)
        self.assertIn(f"chmod 755 {folder}/no-wait.d/70-nizho-recheck", build)
        self.assertIn(f"ln -s no-wait.d/70-nizho-recheck {folder}/70-nizho-recheck", build)
        self.assertIn(f"test -x {folder}/70-nizho-recheck", build)


if __name__ == "__main__":
    unittest.main()
