#!/usr/bin/env python3
"""The small privacy panel of the top bar and the Dashboard say the same about encrypted DNS.

For every value nizhod can report, the words of desktop/plasma-statuspill/contents/ui/Rows.js (run in node) are
compared with those of nizho-shell/nizho-dashboard/src/checks.rs (dns_row and Row::words, read from the source).
Both are the plain value, without what nizhod says about a network's own server: scripts/qml/tst_rows.qml and
checks.rs test that part. The line about a VPN for its own names is compared too.
"""
import json, pathlib, re, shutil, subprocess, sys, unittest

ROOT = pathlib.Path(__file__).resolve().parent.parent
ROWS = ROOT / "desktop/plasma-statuspill/contents/ui/Rows.js"
CHECKS = (ROOT / "nizho-shell/nizho-dashboard/src/checks.rs").read_text(encoding="utf-8")
COMMON = (ROOT / "nizho-shell/nizho-shell-common/src/dns.rs").read_text(encoding="utf-8")

# Where the two may differ, and why.
APART = {
    # The panel has no state of its own for "not read yet": it says so for the whole list.
    "something new": ("Checking…", "Unavailable"),
    # Allowed by the person. nizhod names the network beside it, and then both say "Changed, not encrypted"
    # (tst_rows.qml, dns_changed_words); these are the words without that record.
    "ForcedPlaintext": ("Off on this network", "Changed, not encrypted"),
}


def values():
    """Every value nizhod reports, as DnsStatus::as_str writes them, and one it does not know."""
    body = re.search(r"pub fn as_str\(&self\) -> &str \{\s*match self \{(.*?)\n        \}", COMMON, re.S)[1]
    return re.findall(r'Self::(\w+)\s*=> "(\w+)"', body) + [("Unknown", "something new")]


def dashboard():
    words = dict(re.findall(r'Row::(\w+) => "([^"]+)"', re.search(r"pub fn words\(self\).*?\n    \}\n", CHECKS, re.S)[0]))
    arms = re.search(r"pub fn dns_row\(status: &DnsStatus\) -> Row \{\s*match status \{(.*?)\n    \}", CHECKS, re.S)[1]
    named = dict(re.findall(r"DnsStatus::(\w+)(?:\(_\))? => Row::(\w+)", arms))
    rest = re.search(r"d => if d\.is_encrypted\(\) \{ Row::(\w+) \} else \{ Row::(\w+) \}", arms)
    encrypted = re.findall(r"matches!\(self, Self::(\w+)\)", re.search(r"pub fn is_encrypted.*?\n    \}", COMMON, re.S)[0])
    return {value: words[named.get(name) or (rest[1] if name in encrypted else rest[2])] for name, value in values()}


def panel():
    node = shutil.which("node")
    if not node:
        sys.exit("node is needed to run Rows.js")
    script = ROWS.read_text(encoding="utf-8").replace(".pragma library", "") + \
        "\nconsole.log(JSON.stringify(Object.fromEntries(%s.map(function (v) { return [v, stateOf('dns', v)] }))))" % json.dumps([v for _, v in values()])
    return json.loads(subprocess.run([node, "-e", script], capture_output=True, text=True, check=True, timeout=60).stdout)


class Same(unittest.TestCase):
    def test_every_value_of_nizhod_is_compared(self):
        self.assertEqual(sorted(v for _, v in values()), sorted(["Encrypted", "Plaintext", "Degraded", "ForcedPlaintext", "PausedForSignIn",
                                                                 "VpnDns", "ServerUnreachable", "Offline", "Error", "something new"]))

    def test_the_panel_says_what_the_dashboard_says(self):
        there, here = dashboard(), panel()
        for value in there:
            with self.subTest(value=value):
                if value in APART:
                    self.assertEqual((there[value], here[value]), APART[value])
                else:
                    self.assertEqual(here[value], there[value])

    def test_a_pause_counts_as_out_in_both(self):
        """The Dashboard's count takes a pause as "needs attention"; the panel's count and its name in the bar do too."""
        self.assertIn("Row::Attention | Row::Paused | Row::Blocked", CHECKS)
        script = ROWS.read_text(encoding="utf-8").replace(".pragma library", "") + """
            var st = ROWS.map(function () { return CONFIGURED }); st[0] = stateOf("dns", "PausedForSignIn"); st[1] = CHANGED
            console.log(JSON.stringify([isOut(st[0]), words(st), singleOut(st), level(st)]))"""
        out = json.loads(subprocess.run([shutil.which("node") or "node", "-e", script], capture_output=True, text=True, timeout=60).stdout or "null")
        self.assertEqual(out, [True, "4 of 6 in place, 1 changed, 1 needs attention", "Encrypted DNS (DoT)", "partial"])

    def test_a_vpn_for_its_own_names_is_told_in_the_same_words(self):
        source = (ROOT / "nizho-shell/nizho-dashboard/src/dns.rs").read_text(encoding="utf-8")
        body = re.search(r"pub fn dns_own_names_words\(.*?\n}\n", source, re.S)[0]
        there = {how: words.replace("{names}", "a.example").replace("{what}", "X") for how, words in re.findall(r'"(\w+)" => Some\(format!\("([^"]+)"\)\)', body)}
        self.assertEqual(sorted(there), ["outside", "plain", "public"])
        script = ROWS.read_text(encoding="utf-8").replace(".pragma library", "") + \
            "\nconsole.log(JSON.stringify(%s.map(function (h) { return ownNames([{ id: 'dns-vpn', domains: 'a.example', what: 'X', how: h }]) })))" % json.dumps(list(there))
        here = json.loads(subprocess.run([shutil.which("node") or "node", "-e", script], capture_output=True, text=True, timeout=60).stdout or "null")
        self.assertEqual(here, list(there.values()))


if __name__ == "__main__":
    unittest.main()
