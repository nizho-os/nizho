#!/usr/bin/env python3
"""Check that two things the documents say still match the code, offline.

    python3 -I scripts/test-doc-words.py

docs/VPN.md was written from the package list of a built image: the VPN packages come with Fedora's desktop group.
This test cannot read an image. It fails when the Containerfile starts to name one of the packages the document calls
missing, or to remove one of those it relies on, so that the document is written again.
docs/RECOVERY.md and the installer both say that a firmware update can make the computer ask for the recovery key.
"""
import re
import sys
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent


def text(path):
    return (ROOT / path).read_text(encoding="utf-8")


def commands():
    """The Containerfile without its comments, one command to a line."""
    lines = [l for l in text("Containerfile").splitlines() if not l.lstrip().startswith("#")]
    return "\n".join(lines).replace("\\\n", " ")


class VpnTest(unittest.TestCase):
    def test_what_is_called_missing_is_not_added(self):
        found = re.findall(r"kernel-modules-extra|NetworkManager-(?:sstp|strongswan)|plasma-nm-(?:sstp|strongswan)", commands())
        self.assertEqual(found, [], "the image gained a VPN part: write docs/VPN.md and NOT-WORKING-YET.md again")

    def test_what_is_relied_on_is_not_removed(self):
        for removal in re.findall(r"\b(?:dnf5?|rpm) (?:remove|-e)\b[^;&|\n]*", commands()):
            self.assertIsNone(re.search(r"NetworkManager|plasma-nm|openvpn|openconnect|libreswan|vpnc|pptp|wireguard", removal), removal)

    def test_both_lists_say_l2tp_cannot_be_counted_on(self):
        self.assertIn("| L2TP, with or without IPsec | Cannot be expected to connect", text("docs/VPN.md"))
        self.assertIn("**L2TP VPNs.**", text("docs/NOT-WORKING-YET.md"))


class FirmwareKeyTest(unittest.TestCase):
    def test_the_installer_and_the_recovery_page_say_the_same(self):
        self.assertIn("after some firmware updates", text("nizho-shell/nizho-install-ui/src/main.rs"))
        page = " ".join(text("docs/RECOVERY.md").split())
        self.assertIn("can stop accepting the PIN after a firmware update, and Nizho then asks for the key", page)


class CiTest(unittest.TestCase):
    def test_this_check_runs_in_ci(self):
        body = text(".github/workflows/checks.yml")
        self.assertIn("run: python3 -I scripts/test-doc-words.py", body)
        self.assertEqual(body.count('- "scripts/test-doc-words.py"'), 2)
        for path in ('- "Containerfile"', '- "docs/VPN.md"', '- "docs/RECOVERY.md"', '- "docs/NOT-WORKING-YET.md"'):
            self.assertEqual(body.count(path), 2, path)


if __name__ == "__main__":
    sys.exit(unittest.main(verbosity=1))
