#!/usr/bin/env python3
"""Every script that calls `nizho-install apply` tells it what was confirmed. Offline and unprivileged.

    python3 -I scripts/test-install-callers.py

Without those options apply stops with its usage text (exit 2). The live ISO's test (scripts/live-iso) is
the only automatic install onto a disk, and its workflow does not run on a push to main. Nothing is installed here.
"""
import re
import subprocess
import tempfile
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
RUN = ROOT / "scripts/live-iso/run.sh"
CALL = re.compile(r"""nizho-install['"]?\s+['"]?apply\b""")


def needed():
    """The options apply must have, from the program's own usage text: those outside square brackets."""
    usage = re.search(r'nizho-install apply (--plan [^(\\"]*)', (ROOT / "nizho-install/src/main.rs").read_text().split("fn usage()")[1])
    return re.findall(r"--[a-z]+", re.sub(r"\[[^]]*\]", "", usage[1]))


def calls():
    """(place, call) for each call in the scripts, the system files, the workflows and the documents."""
    files = [p for d in ("scripts", "system", "docs", ".github") for p in sorted((ROOT / d).rglob("*"))] + sorted(ROOT.glob("*.md"))
    for p in files:
        if not p.is_file() or p.is_symlink() or p == Path(__file__).resolve():
            continue
        try:
            text = p.read_text()
        except UnicodeDecodeError:
            continue
        for line in text.replace("\\\n", " ").splitlines():
            if CALL.search(line) and not line.lstrip().startswith("#"):
                yield p.relative_to(ROOT).as_posix(), line.strip()


class Callers(unittest.TestCase):
    def test_every_call_has_the_options_apply_needs(self):
        want = needed()
        self.assertEqual(want, ["--plan", "--disk", "--size", "--mode", "--encrypt"])
        found = list(calls())
        for script in ("run.sh", "whole-disk.sh"):
            self.assertIn(f"scripts/live-iso/{script}", [place for place, _ in found])
        for place, call in found:
            with self.subTest(place=place):
                self.assertEqual([o for o in want if not re.search(rf"{o}(?![a-z-])", call)], [], call)

    def words(self, *args):
        """What the machine's shell makes of run.sh's apply_words, as S hands it over: one string."""
        made = re.search(r"^apply_words\(\) \{.*?^\}\n", RUN.read_text(), re.S | re.M)
        self.assertIsNotNone(made, "run.sh has no apply_words")
        line = subprocess.run(["bash", "-euc", made[0] + 'apply_words "$@"', "run.sh", *args], check=True, capture_output=True, text=True).stdout
        out = subprocess.run(["bash", "-c", f"set -- {line}; printf '%s\\0' \"$@\""], check=True, capture_output=True, text=True).stdout
        return out.split("\0")[:-1]

    def test_the_live_iso_test_says_what_the_layout_asked_for(self):
        plain = ["/usr/libexec/nizho-install", "apply", "--plan", "/run/nizho-install/plan.json", "--disk", "/dev/vda",
                 "--size", "85899345920", "--mode", "free", "--encrypt", "yes"]
        self.assertEqual(self.words("85899345920", "", "new"), plain)
        self.assertEqual(self.words("85899345920", "", "shared"), plain + ["--shares", "/dev/vda1"])
        odd = "WD 1; $(x) 'y'"
        self.assertEqual(self.words("85899345920", odd, "new"), plain + ["--serial", odd])

    def test_a_stopped_install_is_named_before_a_missing_key(self):
        """27 December 2026: an install that stopped while partitioning was reported as a missing TPM key."""
        text = (ROOT / "scripts/live-iso/whole-disk.sh").read_text()
        block = re.search(r'^if \[ "\$ENC" = yes \]; then\n  if grep -rqF -e "\$PIN".*?(?=^if grep -q "verify FAILED")', text, re.S | re.M)
        self.assertIsNotNone(block, "whole-disk.sh does not look at the install log")

        def said(rc, log):
            with tempfile.TemporaryDirectory() as d, tempfile.TemporaryDirectory() as w:
                Path(d, "install.log").write_text(log)
                Path(d, "window.err").write_text("Device or resource busy")
                script = 'fail() { echo "$1"; exit 1; }\npass() { :; }\n' + block[0] + "echo fine"
                Path(w, "recovery-key").write_text("cbdefghi-jklnrtuv")
                env = {"PATH": "/usr/bin:/bin", "BASE": "window", "ENC": "yes", "PIN": "482915", "OUT": d, "W": w, "rc": str(rc)}
                return subprocess.run(["bash", "-euc", script], env=env, capture_output=True, text=True).stdout.strip()

        tried = "$ NEWPIN=… systemd-cryptenroll --tpm2-with-pin=yes /dev/vdb3\n"
        self.assertEqual(said(1, "== partition\n"), "the install did not go as expected (exit 1): Device or resource busy")
        self.assertEqual(said(0, tried), "no TPM key with a PIN was added")
        self.assertEqual(said(0, tried + "added a TPM key that needs the PIN (bound to PCR 7)\n"), "fine")
        self.assertEqual(said(1, "482915\n"), "the PIN is in the install log")


if __name__ == "__main__":
    unittest.main()
