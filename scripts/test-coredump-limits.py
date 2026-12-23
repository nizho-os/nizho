#!/usr/bin/env python3
"""The crash-dump limits (system/coredump/50-nizho-limits.conf) and that the image installs them.

    python3 -I scripts/test-coredump-limits.py

What systemd does with each setting was read in its source (v259, src/coredump); the comments in the
file say so. Whether a real crash of a process with a very large address space is cut off at the limit
can only be shown on a running system: scripts/vm-test-coredump.sh, in a test VM, never on a computer in use.
"""
import configparser
import re
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
CONF = ROOT / "system" / "coredump" / "50-nizho-limits.conf"
CONTAINERFILE = (ROOT / "Containerfile").read_text()
UNITS = {"K": 1 << 10, "M": 1 << 20, "G": 1 << 30, "T": 1 << 40}
GIB = 1 << 30
MIB = 1 << 20


def size(text):
    m = re.fullmatch(r"(\d+)([KMGT]?)", text)
    assert m, f"not a size systemd reads: {text!r}"
    return int(m.group(1)) * UNITS.get(m.group(2), 1)


def settings():
    parser = configparser.ConfigParser(delimiters=("=",), comment_prefixes=("#",))
    parser.optionxform = str
    parser.read_string(CONF.read_text())
    return parser


class CoredumpLimits(unittest.TestCase):
    def test_only_the_coredump_section_and_the_four_limits(self):
        parser = settings()
        self.assertEqual(parser.sections(), ["Coredump"])
        self.assertEqual(sorted(parser["Coredump"]), ["ExternalSizeMax", "KeepFree", "MaxUse", "ProcessSizeMax"])

    def test_one_dump_is_capped_while_it_is_written(self):
        c = settings()["Coredump"]
        process, external = size(c["ProcessSizeMax"]), size(c["ExternalSizeMax"])
        # systemd writes up to the LARGER of the two, so one small value alone limits nothing.
        self.assertLessEqual(max(process, external), 2 * GIB, "a dump may take at most 2 GiB while it is written")
        self.assertEqual(process, external, "the same value: what is kept can also be read for a backtrace")

    def test_ordinary_application_dumps_are_still_recorded_whole(self):
        c = settings()["Coredump"]
        # Measured: 354 MiB to 1214 MiB uncompressed for dumps of 22 to 36 MiB compressed.
        self.assertGreaterEqual(min(size(c["ProcessSizeMax"]), size(c["ExternalSizeMax"])), 1536 * MIB)
        self.assertGreaterEqual(size(c["MaxUse"]), 10 * 40 * MIB, "room for at least ten dumps of 40 MiB")

    def test_total_and_free_space(self):
        c = settings()["Coredump"]
        self.assertLessEqual(size(c["MaxUse"]), 2 * GIB)
        self.assertGreaterEqual(size(c["KeepFree"]), 2 * size(c["ProcessSizeMax"]),
                                "older dumps go before the space for a new one (and its compressed copy) runs short")
        self.assertNotEqual(size(c["MaxUse"]), 0, "0 would switch the limit off")
        self.assertNotEqual(size(c["KeepFree"]), 0, "0 would switch the limit off")

    def test_dumps_are_not_switched_off(self):
        text = CONF.read_text()
        self.assertNotRegex(text, r"(?m)^Storage\s*=")
        self.assertNotRegex(text, r"(?m)^(ProcessSizeMax|ExternalSizeMax)\s*=\s*0\s*$")

    def test_the_image_installs_it_and_checks_what_systemd_reads(self):
        self.assertIn("COPY system/coredump/50-nizho-limits.conf /usr/lib/systemd/coredump.conf.d/50-nizho-limits.conf\n", CONTAINERFILE)
        self.assertRegex(CONTAINERFILE, r"systemd-analyze cat-config systemd/coredump\.conf")
        copy = CONTAINERFILE.index("COPY system/coredump/50-nizho-limits.conf")
        final_stage = CONTAINERFILE.index("\nFROM quay.io/fedora/fedora-bootc")
        check = CONTAINERFILE.index("systemd-analyze cat-config systemd/coredump.conf")
        self.assertLess(copy, final_stage)
        self.assertGreater(check, CONTAINERFILE.index("\nCOPY --from=files / /"), "checked after the file is in the image")

    def test_the_comments_claim_what_the_settings_do(self):
        text = CONF.read_text().lower()
        for phrase in ("never stop", "cut off", "not covered"):
            self.assertIn(phrase, text)
        for word in ("cannot fill", "never fills", "protected", "secure"):
            self.assertNotIn(word, text)


if __name__ == "__main__":
    unittest.main(verbosity=1)
