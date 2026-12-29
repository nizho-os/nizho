#!/usr/bin/env python3
"""This computer's name on the local network: avahi browses but does not publish, and the resolver answers for no name.

Runs the Containerfile's avahi RUN step against copies of avahi's settings file; never touches the machine.

    python3 -I scripts/test-local-names.py
"""
import configparser
import re
import subprocess
import tempfile
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
CONTAINERFILE = (ROOT / "Containerfile").read_text()
REAL = "/etc/avahi/avahi-daemon.conf"
# avahi 0.8/0.9 as packaged: the setting is there as a comment.
STOCK = """[server]
#host-name=foo
use-ipv4=yes
use-ipv6=yes
ratelimit-interval-usec=1000000
ratelimit-burst=1000

[wide-area]
enable-wide-area=yes

[publish]
#disable-publishing=no
#disable-user-service-publishing=no
publish-hinfo=no
publish-workstation=no

[reflector]
#enable-reflector=no

[rlimits]
rlimit-nproc=3
"""


def avahi_step():
    steps = [m for m in re.findall(r"^RUN (.*(?:(?<=\\)\n.*)*)", CONTAINERFILE, re.M) if REAL in m]
    assert len(steps) == 1, f"expected one RUN step for {REAL}, found {len(steps)}"
    return steps[0].replace("\\\n", " ")


def run_step(text):
    """Runs the step on a file holding `text` (None: no file). Returns (exit code, the file's text or None)."""
    with tempfile.TemporaryDirectory(prefix="nizho-local-names-test-") as d:
        conf = Path(d) / "avahi-daemon.conf"
        if text is not None:
            conf.write_text(text)
        r = subprocess.run(["sh", "-c", avahi_step().replace(REAL, str(conf))], capture_output=True, text=True)
        return r.returncode, conf.read_text() if conf.exists() else None


def publish_section(text):
    parser = configparser.ConfigParser(delimiters=("=",), comment_prefixes=("#",), strict=True)
    parser.read_string(text)
    return dict(parser["publish"])


class Avahi(unittest.TestCase):
    def test_publishing_is_turned_off_and_nothing_else_changes(self):
        code, text = run_step(STOCK)
        self.assertEqual(code, 0)
        self.assertEqual(publish_section(text)["disable-publishing"], "yes")
        added = [line for line in text.splitlines() if line not in STOCK.splitlines()]
        self.assertEqual(added, ["disable-publishing=yes"])
        self.assertEqual([line for line in STOCK.splitlines() if line not in text.splitlines()], [])
        # Finding printers on home networks is browsing, which stays: the daemon itself is not disabled or masked here.
        self.assertNotIn("enable-dbus=no", text)

    def test_a_file_that_already_allows_publishing_is_changed_once(self):
        code, text = run_step(STOCK.replace("#disable-publishing=no", "disable-publishing=no"))
        self.assertEqual(code, 0)
        self.assertEqual(publish_section(text)["disable-publishing"], "yes")
        self.assertEqual(text.count("disable-publishing="), 1)

    def test_running_twice_changes_nothing_more(self):
        _, once = run_step(STOCK)
        _, twice = run_step(once)
        self.assertEqual(once, twice)

    def test_the_build_fails_when_the_setting_cannot_land(self):
        code, _ = run_step("[server]\nuse-ipv4=yes\n")
        self.assertNotEqual(code, 0, "a file without a [publish] section must stop the build")

    def test_an_image_without_avahi_still_builds(self):
        code, text = run_step(None)
        self.assertEqual((code, text), (0, None))

    def test_the_step_comes_after_the_packages_are_installed(self):
        final = CONTAINERFILE[CONTAINERFILE.rindex("\nFROM "):]
        self.assertIn(REAL, final)
        self.assertLess(final.rindex("dnf "), final.index(REAL), "a later package install could bring the file back")


class Resolver(unittest.TestCase):
    def test_the_resolver_file_turns_llmnr_and_mdns_off(self):
        source = (ROOT / "nizhod/src/enforcers/dns.rs").read_text()
        lines = [l for l in source.splitlines() if l.strip().startswith('"[Resolve]') and "DNSOverTLS=yes" in l]
        self.assertEqual(len(lines), 1, "one place writes the resolver file")
        self.assertIn("\\nLLMNR=no\\nMulticastDNS=no\\n", lines[0])
        shipped = (ROOT / "nizhod/99-nizhod-dot.conf").read_text()
        self.assertTrue({"LLMNR=no", "MulticastDNS=no"} <= set(shipped.splitlines()), shipped)


if __name__ == "__main__":
    unittest.main()
