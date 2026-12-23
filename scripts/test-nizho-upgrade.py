#!/usr/bin/env python3
"""Test system/nizho-upgrade with a fake rpm-ostree and a fake bootc, offline and unprivileged.

    python3 -I scripts/test-nizho-upgrade.py

The fakes write their argument lists to a log file and print what a test puts next to them. Real bootc,
rpm-ostree, systemctl and notifications are never called, and nothing outside a temporary folder is written.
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
if [ "$1" = status ]; then
  [ -e "$FAKE_DIR/bootc.json" ] || exit 1
  cat "$FAKE_DIR/bootc.json"
  exit 0
fi
if [ "$2" = --check ] && [ -e "$FAKE_DIR/check.txt" ]; then cat "$FAKE_DIR/check.txt"; fi
exit "${FAKE_EXIT:-0}"
"""
OTHER = """#!/bin/sh
printf '%s\\n' "${0##*/} $*" >> "$FAKE_LOG"
exit "${FAKE_EXIT:-0}"
"""
OLD, NEW, NEWER = "sha256:" + "a" * 64, "sha256:" + "b" * 64, "sha256:" + "c" * 64


def image(digest, built="2026-12-21T03:00:00Z", version="44.2"):
    return {"image": {"imageDigest": digest, "version": version, "timestamp": built}}


def deployment(booted=False, staged=False, **fields):
    return {"booted": booted, "staged": staged, **fields}


class UpgradeTest(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.dir = Path(tmp.name)
        for name, body in (("rpm-ostree", RPMOSTREE), ("bootc", BOOTC), ("systemctl", OTHER), ("gdbus", OTHER)):
            (self.dir / name).write_text(body)
            (self.dir / name).chmod(0o755)
        self.log = self.dir / "log"
        self.log.write_text("")

    def status(self, *deployments):
        (self.dir / "status.json").write_text(json.dumps({"deployments": list(deployments)}) + "\n")

    def run_helper(self, *args, **extra):
        env = {"PATH": "/usr/bin:/bin", "NIZHO_UPGRADE_TEST": "1", "FAKE_LOG": str(self.log), "FAKE_DIR": str(self.dir),
               "NIZHO_UPGRADE_RPMOSTREE": str(self.dir / "rpm-ostree"), "NIZHO_UPGRADE_BOOTC": str(self.dir / "bootc"),
               "NIZHO_UPGRADE_SYSTEMCTL": str(self.dir / "systemctl"), "NIZHO_UPGRADE_GDBUS": str(self.dir / "gdbus"),
               "NIZHO_UPGRADE_STATE": str(self.dir / "state"), "NIZHO_UPGRADE_BOOT_ID": str(self.dir / "boot_id"),
               "NIZHO_UPGRADE_PUBLISHED": str(self.dir / "published.json"),
               "XDG_STATE_HOME": str(self.dir / "home-state"), "HOME": str(self.dir)}
        env.update(extra)
        return subprocess.run([sys.executable, "-I", str(SCRIPT), *args], env=env, capture_output=True, text=True,
                              stdin=subprocess.DEVNULL)

    def runs(self):
        """What was run, without the status questions and the status refresh."""
        quiet = ("rpm-ostree status --json", "bootc status --json --format-version=1",
                 "systemctl start --no-block nizho-bootc-status.service")
        return [l for l in self.log.read_text().splitlines() if l not in quiet]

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

    def test_the_updates_app_uses_it(self):
        text = (ROOT / "nizho-shell" / "nizho-update" / "src" / "operation.rs").read_text()
        self.assertIn('HELPER: &str = "/usr/libexec/nizho-upgrade"', text)
        self.assertIn('["pkexec", HELPER]', text)
        self.assertNotIn("sudo", text)
        self.assertNotIn("bootc upgrade", text.replace("//", "\n"))

    def test_every_action_keeps_the_password_question(self):
        policy = (ROOT / "system" / "polkit" / "org.nizho.update.policy").read_text()
        self.assertEqual(policy.count("<action id="), 3)
        for tag in ("allow_any", "allow_inactive", "allow_active"):
            self.assertEqual(policy.count(f"<{tag}>auth_admin</{tag}>"), 3, tag)
        for verb in ("check", "upgrade", "rollback"):
            self.assertIn(f'<annotate key="org.freedesktop.policykit.exec.argv1">{verb}</annotate>', policy)


class FailedUpdateTest(unittest.TestCase):
    """A version that did not start: noted before the restart, held afterwards, told once."""

    setUp, run_helper, runs = UpgradeTest.setUp, UpgradeTest.run_helper, UpgradeTest.runs

    def bootc(self, booted, staged=None, rollback=None, cached=None):
        status = {"booted": image(booted), "staged": None, "rollback": None}
        if cached:
            status["booted"]["cachedUpdate"] = {"imageDigest": cached}
        if staged:
            status["staged"] = image(staged)
        if rollback:
            status["rollback"] = image(rollback)
        (self.dir / "bootc.json").write_text(json.dumps({"status": status}))

    def start(self, boot):
        (self.dir / "boot_id").write_text(boot + "\n")

    def record(self):
        try:
            return json.loads((self.dir / "state" / "record.json").read_text())
        except FileNotFoundError:
            return {}

    def offer(self, digest):
        (self.dir / "check.txt").write_text(f"Update available for: docker://x\n  Version: 44.3\n  Digest: {digest}\n")

    def fail_update(self):
        """OLD stages NEW, restarts, and ends up on OLD again with NEW as the rollback."""
        self.start("one")
        self.bootc(OLD, staged=NEW)
        self.assertEqual(self.run_helper("record").returncode, 0)
        self.assertEqual(self.record()["pending"]["digest"], NEW)
        self.start("two")
        self.bootc(NEW, rollback=OLD)
        self.run_helper("record")
        self.assertNotIn("failed", self.record())
        self.start("three")
        self.bootc(OLD, rollback=NEW)
        self.run_helper("record")
        self.log.write_text("")

    def test_the_status_unit_records_from_the_published_file_without_asking_bootc(self):
        self.start("one")
        (self.dir / "published.json").write_text(json.dumps({"status": {"booted": image(OLD), "staged": image(NEW)}}))
        self.assertEqual(self.run_helper("record", "--published").returncode, 0)
        self.assertEqual(self.record()["pending"]["digest"], NEW)
        self.assertFalse(self.log.exists() and "bootc" in self.log.read_text())

    def test_without_a_published_file_nothing_is_recorded_or_asked(self):
        self.bootc(OLD, staged=NEW)
        self.assertEqual(self.run_helper("record", "--published").returncode, 0)
        self.assertEqual(self.record(), {})
        self.assertFalse(self.log.exists() and "bootc" in self.log.read_text())
        unit = (ROOT / "system" / "systemd" / "nizho-bootc-status.service").read_text()
        self.assertIn("ExecStartPost=-/usr/libexec/nizho-upgrade record --published\n", unit)
        self.assertEqual(self.run_helper("check", "--published").returncode, 2)

    def test_a_version_that_did_not_start_is_marked_with_its_date(self):
        self.fail_update()
        self.assertEqual(self.record(), {"failed": {"digest": NEW, "version": "44.2", "built": "2026-12-21T03:00:00Z"}})
        self.assertEqual(oct((self.dir / "state" / "record.json").stat().st_mode & 0o777), "0o644")

    def test_the_same_image_is_not_downloaded_again(self):
        self.fail_update()
        self.offer(NEW)
        result = self.run_helper("upgrade", "--quiet")
        self.assertEqual(result.returncode, 0)
        self.assertIn("held the version that did not start properly", result.stdout)
        self.assertEqual(self.runs(), ["bootc upgrade --check"])

    def test_check_says_when_only_the_failed_version_is_offered(self):
        self.fail_update()
        self.offer(NEW)
        self.assertIn("held the version", self.run_helper("check").stdout)
        self.offer(NEWER)
        self.assertNotIn("held the version", self.run_helper("check").stdout)

    def test_the_cached_update_is_used_when_the_check_names_no_digest(self):
        self.fail_update()
        self.bootc(OLD, rollback=NEW, cached=NEW)
        self.run_helper("upgrade")
        self.assertNotIn("bootc upgrade", self.runs())

    def test_a_newer_image_downloads(self):
        self.fail_update()
        self.offer(NEWER)
        self.run_helper("upgrade", "--quiet")
        self.assertEqual(self.runs(), ["bootc upgrade --check", "bootc upgrade --quiet"])

    def test_retry_downloads_the_failed_one_and_forgets_it(self):
        self.fail_update()
        self.offer(NEW)
        self.run_helper("upgrade", "--retry")
        self.assertEqual(self.runs(), ["bootc upgrade"])
        self.assertNotIn("failed", self.record())

    def test_a_good_start_clears_the_watch(self):
        self.start("one")
        self.bootc(OLD, staged=NEW)
        self.run_helper("record")
        self.start("two")
        self.bootc(NEW, rollback=OLD)
        self.run_helper("record-good")
        self.assertEqual(self.record(), {})
        # Going back later, by any route, is not a failed update.
        self.start("three")
        self.bootc(OLD, rollback=NEW)
        self.run_helper("record")
        self.assertEqual(self.record(), {})

    def test_going_back_on_purpose_is_not_a_failure(self):
        self.start("one")
        self.bootc(OLD, staged=NEW)
        self.run_helper("record")
        self.start("two")
        self.bootc(NEW, rollback=OLD)
        self.log.write_text("")
        self.assertEqual(self.run_helper("rollback").returncode, 0)
        self.assertEqual(self.runs(), ["bootc rollback"])
        self.start("three")
        self.bootc(OLD, rollback=NEW)
        self.run_helper("record")
        self.assertEqual(self.record(), {})

    def test_an_update_that_was_never_applied_is_not_a_failure(self):
        self.start("one")
        self.bootc(OLD, staged=NEW)
        self.run_helper("record")
        self.start("two")
        self.bootc(OLD, rollback=NEWER)
        self.run_helper("record")
        self.assertEqual(self.record(), {})

    def test_the_same_start_never_marks_a_failure(self):
        self.start("one")
        self.bootc(OLD, staged=NEW)
        self.run_helper("record")
        self.bootc(OLD, rollback=NEW)
        self.run_helper("record")
        self.assertEqual(self.record()["pending"]["digest"], NEW)

    def test_a_download_that_will_not_apply_is_not_watched(self):
        self.start("one")
        (self.dir / "bootc.json").write_text(json.dumps(
            {"status": {"booted": image(OLD), "staged": dict(image(NEW), downloadOnly=True)}}))
        self.run_helper("record")
        self.assertEqual(self.record(), {})

    def test_a_damaged_record_or_status_changes_nothing(self):
        (self.dir / "state").mkdir()
        (self.dir / "state" / "record.json").write_text("not json")
        self.assertEqual(self.run_helper("record").returncode, 0)
        self.assertEqual((self.dir / "state" / "record.json").read_text(), "not json")
        self.run_helper("upgrade", "--quiet")
        self.assertEqual(self.runs(), ["bootc upgrade --quiet"])

    def test_the_user_is_told_once_with_the_date(self):
        self.fail_update()
        self.assertEqual(self.run_helper("notice").returncode, 0)
        self.run_helper("notice")
        sent = [l for l in self.runs() if l.startswith("gdbus ")]
        self.assertEqual(len(sent), 1, sent)
        self.assertIn("The version built on 21 December 2026 will not be downloaded again", sent[0])

    def test_nothing_is_said_without_a_failure(self):
        self.run_helper("notice")
        self.assertEqual(self.runs(), [])

    def test_a_notice_that_could_not_be_shown_is_tried_again(self):
        self.fail_update()
        self.run_helper("notice", FAKE_EXIT="1")
        self.run_helper("notice")
        self.assertEqual(len([l for l in self.runs() if l.startswith("gdbus ")]), 2)

    def test_retry_belongs_to_upgrade_only(self):
        for args in (["check", "--retry"], ["rollback", "--quiet"], ["notice", "--retry"]):
            self.assertEqual(self.run_helper(*args).returncode, 2, args)
        self.assertEqual(self.runs(), [])


if __name__ == "__main__":
    unittest.main()
