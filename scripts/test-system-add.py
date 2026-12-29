#!/usr/bin/env python3
"""Test system/nizho-system-add with a fake rpm-ostree, offline and unprivileged.

    python3 -I scripts/test-system-add.py

The fake only writes its argument list to a log file. Real rpm-ostree is never called.
"""
import os
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
SCRIPT = ROOT / "system" / "nizho-system-add"
POLICY = ROOT / "system" / "polkit" / "org.nizho.system-add.policy"
FAKE = ('#!/bin/sh\nprintf \'%s\\n\' "$*" >> "$FAKE_LOG"\n'
        'for a; do case $a in *.rpm) cp "$a" "$FAKE_LOG.copy"; stat -c %a "$a" > "$FAKE_LOG.mode"; '
        'stat -c %a "$(dirname "$a")" > "$FAKE_LOG.dirmode";; esac; done\n'
        'exit "${FAKE_EXIT:-0}"\n')


class HelperTest(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.dir = Path(tmp.name)
        self.fake = self.dir / "rpm-ostree"
        self.fake.write_text(FAKE)
        self.fake.chmod(0o755)
        self.log = self.dir / "log"
        self.log.write_text("")
        self.copies = self.dir / "copies"

    def run_helper(self, *args, **extra):
        env = {"PATH": "/usr/bin:/bin", "NIZHO_SYSTEM_ADD_TEST": "1", "NIZHO_SYSTEM_ADD_RPMOSTREE": str(self.fake),
               "NIZHO_SYSTEM_ADD_DIR": str(self.copies), "FAKE_LOG": str(self.log)}
        env.update(extra)
        return subprocess.run([sys.executable, "-I", str(SCRIPT), *args], env=env, capture_output=True, text=True,
                              stdin=subprocess.DEVNULL)

    def calls(self):
        return self.log.read_text().splitlines()

    def rpm(self, name="a.rpm", body=b"\xed\xab\xee\xdbrest"):
        path = self.dir / name
        path.write_bytes(body)
        return path

    def test_install_names_run_rpm_ostree_install(self):
        self.assertEqual(self.run_helper("install", "htop", "tmux").returncode, 0)
        self.assertEqual(self.calls(), ["install htop tmux"])

    def test_uninstall_runs_rpm_ostree_uninstall(self):
        self.assertEqual(self.run_helper("uninstall", "htop").returncode, 0)
        self.assertEqual(self.calls(), ["uninstall htop"])

    def test_the_exit_status_of_rpm_ostree_passes_through(self):
        self.assertEqual(self.run_helper("install", "htop", FAKE_EXIT="1").returncode, 1)

    def test_options_and_odd_names_are_refused_with_status_two(self):
        for bad in (["install", "-y"], ["install", "--best", "htop"], ["install", "a b"], ["install", "a;b"],
                    ["install", "$(x)"], ["install", ""], ["install", "../x"], ["install", "x/y"],
                    ["uninstall", "/tmp/x.rpm"], ["frobnicate", "x"], ["install"], [], ["--help"]):
            self.assertEqual(self.run_helper(*bad).returncode, 2, bad)
        self.assertEqual(self.calls(), [])

    def test_a_good_rpm_is_copied_privately_installed_and_the_copy_deleted(self):
        path = self.rpm()
        result = self.run_helper("install", str(path))
        self.assertEqual(result.returncode, 0, result.stderr)
        (call,) = self.calls()
        copy = Path(call.split(" ", 1)[1])
        self.assertEqual(copy.parent, self.copies)
        self.assertNotEqual(copy, path)
        self.assertEqual(Path(str(self.log) + ".copy").read_bytes(), path.read_bytes())
        self.assertEqual(Path(str(self.log) + ".mode").read_text().strip(), "600")
        self.assertEqual(Path(str(self.log) + ".dirmode").read_text().strip(), "700")
        self.assertFalse(copy.exists(), "the copy must be deleted when rpm-ostree returns")
        self.assertEqual(list(self.copies.iterdir()), [])

    def test_the_copy_is_deleted_when_rpm_ostree_fails_too(self):
        self.run_helper("install", str(self.rpm()), FAKE_EXIT="1")
        self.assertEqual(list(self.copies.iterdir()), [])

    def test_a_name_ending_in_rpm_is_not_a_package_name(self):
        for bad in ("relative.rpm", "A.RPM", "x.Rpm"):
            self.assertEqual(self.run_helper("install", bad).returncode, 2, bad)
        self.assertEqual(self.calls(), [])

    def test_rpm_ostree_is_run_by_its_full_path_and_the_test_variables_need_a_non_root_user(self):
        text = SCRIPT.read_text()
        self.assertIn('RPM_OSTREE = "/usr/bin/rpm-ostree"', text)
        self.assertIn('== "1" and os.geteuid() != 0', text)

    def test_odd_rpm_paths_are_refused(self):
        good = self.rpm()
        link = self.dir / "link.rpm"
        link.symlink_to(good)
        for bad in (str(link), str(self.rpm("notrpm.rpm", b"hello")), str(self.dir / "missing.rpm"),
                    str(self.dir / "x.txt"), f"{self.dir}/../{self.dir.name}/a.rpm", str(self.dir)):
            self.assertEqual(self.run_helper("install", bad).returncode, 2, bad)
        self.assertEqual(self.calls(), [])

    def test_a_bad_item_stops_everything_before_rpm_ostree_runs(self):
        self.assertEqual(self.run_helper("install", "htop", "-y").returncode, 2)
        self.assertEqual(self.calls(), [])

    def test_without_the_test_variable_it_needs_root(self):
        env = {"PATH": "/usr/bin:/bin", "NIZHO_SYSTEM_ADD_RPMOSTREE": str(self.fake), "FAKE_LOG": str(self.log)}
        result = subprocess.run([sys.executable, "-I", str(SCRIPT), "install", "htop"], env=env,
                                capture_output=True, text=True)
        if os.geteuid() != 0:
            self.assertEqual(result.returncode, 2)
            self.assertEqual(self.calls(), [])

    def test_a_name_with_a_newline_at_its_end_is_refused(self):
        for bad in (["install", "htop\n"], ["uninstall", "htop\n"], ["install", "htop", "vim\n"], ["install", "\n"]):
            self.assertEqual(self.run_helper(*bad).returncode, 2, bad)
        self.assertEqual(self.calls(), [])


class PolicyTest(unittest.TestCase):
    def test_every_use_asks_for_an_administrator_and_nothing_is_cached(self):
        text = POLICY.read_text()
        self.assertIn('<action id="org.nizho.system-add">', text)
        for kind in ("allow_any", "allow_inactive", "allow_active"):
            self.assertIn(f"<{kind}>auth_admin</{kind}>", text)
        self.assertNotIn("_keep", text)
        self.assertIn('exec.path">/usr/libexec/nizho-system-add<', text)


if __name__ == "__main__":
    unittest.main()
