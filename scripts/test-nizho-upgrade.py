#!/usr/bin/env python3
"""Test system/nizho-upgrade with a fake rpm-ostree and a fake bootc, offline and unprivileged.

    python3 -I scripts/test-nizho-upgrade.py

The fakes only write their argument lists to a log file. Real bootc and rpm-ostree are never called.
"""
import json
import os
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
SCRIPT = ROOT / "system" / "nizho-upgrade"
RPMOSTREE = """#!/bin/sh
printf '%s\\n' "rpm-ostree $*" >> "$FAKE_LOG"
if [ "$1" = status ]; then
  [ -e "$FAKE_DIR/status.json" ] || exit 1
  while IFS= read -r l; do printf '%s\\n' "$l"; done < "$FAKE_DIR/status.json"
  exit 0
fi
exit "${FAKE_EXIT:-0}"
"""
BOOTC = """#!/bin/sh
printf '%s\\n' "bootc $*" >> "$FAKE_LOG"
exit "${FAKE_EXIT:-0}"
"""


def deployment(booted=False, staged=False, **fields):
    return {"booted": booted, "staged": staged, **fields}


class UpgradeTest(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.dir = Path(tmp.name)
        for name, body in (("rpm-ostree", RPMOSTREE), ("bootc", BOOTC)):
            (self.dir / name).write_text(body)
            (self.dir / name).chmod(0o755)
        self.log = self.dir / "log"
        self.log.write_text("")

    def status(self, *deployments):
        (self.dir / "status.json").write_text(json.dumps({"deployments": list(deployments)}) + "\n")

    def run_helper(self, *args, **extra):
        env = {"PATH": "/usr/bin:/bin", "NIZHO_UPGRADE_TEST": "1", "FAKE_LOG": str(self.log), "FAKE_DIR": str(self.dir),
               "NIZHO_UPGRADE_RPMOSTREE": str(self.dir / "rpm-ostree"), "NIZHO_UPGRADE_BOOTC": str(self.dir / "bootc")}
        env.update(extra)
        return subprocess.run([sys.executable, "-I", str(SCRIPT), *args], env=env, capture_output=True, text=True,
                              stdin=subprocess.DEVNULL)

    def runs(self):
        """What was run, without the status questions."""
        return [l for l in self.log.read_text().splitlines() if l != "rpm-ostree status --json"]

    def test_plain_system_uses_bootc(self):
        self.status(deployment(booted=True, **{"requested-packages": [], "requested-local-packages": []}))
        self.assertEqual(self.run_helper("upgrade", "--quiet").returncode, 0)
        self.assertEqual(self.runs(), ["bootc upgrade --quiet"])

    def test_check_with_bootc(self):
        self.status(deployment(booted=True))
        self.run_helper("check")
        self.assertEqual(self.runs(), ["bootc upgrade --check"])

    def test_booted_requested_packages_use_rpm_ostree(self):
        self.status(deployment(booted=True, **{"requested-packages": ["htop"]}))
        self.run_helper("upgrade", "--quiet")
        self.assertEqual(self.runs(), ["rpm-ostree upgrade"])

    def test_staged_requested_local_packages_use_rpm_ostree(self):
        self.status(deployment(booted=True), deployment(staged=True, **{"requested-local-packages": ["a-1-1.x86_64"]}))
        self.run_helper("upgrade")
        self.assertEqual(self.runs(), ["rpm-ostree upgrade"])

    def test_check_with_rpm_ostree(self):
        self.status(deployment(booted=True, **{"requested-packages": ["htop"]}))
        self.run_helper("check")
        self.assertEqual(self.runs(), ["rpm-ostree upgrade --check"])

    def test_a_rollback_deployment_that_is_not_booted_or_staged_does_not_count(self):
        self.status(deployment(booted=True), deployment(**{"requested-packages": ["htop"]}))
        self.run_helper("upgrade")
        self.assertEqual(self.runs(), ["bootc upgrade"])

    def test_unreadable_or_odd_status_falls_back_to_bootc(self):
        self.run_helper("upgrade")  # no status.json: the fake rpm-ostree exits 1
        (self.dir / "status.json").write_text("not json")
        self.run_helper("upgrade")
        (self.dir / "status.json").write_text(json.dumps({"deployments": "x"}) + "\n")
        self.run_helper("upgrade")
        (self.dir / "status.json").write_text("[]")
        self.run_helper("upgrade")
        self.assertEqual(self.runs(), ["bootc upgrade"] * 4)

    def test_missing_rpm_ostree_falls_back_to_bootc(self):
        self.run_helper("upgrade", NIZHO_UPGRADE_RPMOSTREE=str(self.dir / "nowhere"))
        self.assertEqual(self.runs(), ["bootc upgrade"])

    def test_the_exit_status_passes_through(self):
        self.status(deployment(booted=True))
        self.assertEqual(self.run_helper("upgrade", FAKE_EXIT="7").returncode, 7)
        self.status(deployment(booted=True, **{"requested-packages": ["x"]}))
        self.assertEqual(self.run_helper("upgrade", FAKE_EXIT="9").returncode, 9)

    def test_bad_arguments_exit_two(self):
        for args in ([], ["frobnicate"], ["upgrade", "extra"], ["check", "--quiet"], ["--help"]):
            self.assertEqual(self.run_helper(*args).returncode, 2, args)
        self.assertEqual(self.runs(), [])

    def test_the_signature_policy_is_not_touched(self):
        text = SCRIPT.read_text()
        for word in ("policy.json", "insecure", "--disable-verification", "skip-verification"):
            self.assertNotIn(word, text.split('"""', 2)[2], word)

    def test_the_containerfile_runs_it_from_the_update_timer(self):
        text = (ROOT / "Containerfile").read_text()
        self.assertIn("ExecStart=/usr/libexec/nizho-upgrade upgrade --quiet", text)
        self.assertNotIn("ExecStart=/usr/bin/bootc upgrade --quiet", text)
        self.assertIn("COPY system/nizho-upgrade /usr/libexec/nizho-upgrade", text)

    def test_the_units_give_bootc_the_domain_it_needs(self):
        """bootc started by a script of a unit stays in initrc_t or unconfined_service_t, where it may not write a label that
        the version in use does not know. Seen in a VM: such an update was refused every day (fsetxattr: Invalid argument)."""
        line = "SELinuxContext=-system_u:system_r:unconfined_t:s0"
        for name in ("nizho-bootc-status.service", "bootc-fetch-apply-updates.service.d/20-nizho-update-gate.conf"):
            lines = (ROOT / "system" / "systemd" / name).read_text().splitlines()
            self.assertEqual([l for l in lines if l.startswith("SELinuxContext=")], [line], name)
            self.assertGreater(lines.index(line), lines.index("[Service]"), name)

    def test_the_updates_app_uses_it(self):
        text = (ROOT / "nizho-shell" / "nizho-update" / "src" / "operation.rs").read_text()
        self.assertIn("sudo /usr/libexec/nizho-upgrade check", text)
        self.assertIn("sudo /usr/libexec/nizho-upgrade upgrade", text)
        self.assertNotIn('"sudo bootc upgrade', text)


if __name__ == "__main__":
    unittest.main()
