#!/usr/bin/env python3
"""Test system/profile.d/nizho-dnf.sh with fake nizho-dev, dnf and sudo, offline.

    python3 -I scripts/test-dnf-hook.py

The fakes only write their argument lists to a log file and exit with FAKE_EXIT.
"""
import os
import shlex
import subprocess
import tempfile
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
HOOK = ROOT / "system" / "profile.d" / "nizho-dnf.sh"
FAKE = '#!/bin/sh\nprintf \'%s\\n\' "NAME $*" >> "$FAKE_LOG"\nexit "${FAKE_EXIT:-0}"\n'


class HookTest(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.dir = Path(tmp.name)
        self.bin = self.dir / "bin"
        self.bin.mkdir()
        for name in ("nizho-dev", "dnf", "dnf5", "yum", "sudo"):
            fake = self.bin / name
            fake.write_text(FAKE.replace("NAME", name))
            fake.chmod(0o755)
        self.bare = self.dir / "bare"  # the same fakes without nizho-dev
        self.bare.mkdir()
        for name in ("dnf", "sudo"):
            (self.bare / name).write_text(FAKE.replace("NAME", name))
            (self.bare / name).chmod(0o755)
        self.log = self.dir / "log"
        self.log.write_text("")

    def bash(self, script, interactive=True, path=None, **env):
        full = {"PATH": f"{path or self.bin}:/usr/bin:/bin", "HOME": str(self.dir), "FAKE_LOG": str(self.log),
                "NIZHO_DNF_MARKS": str(self.dir / "no-such-file")}
        full.update(env)
        argv = ["bash", "--norc", "--noprofile"] + (["-i"] if interactive else []) + ["-c", f"source {shlex.quote(str(HOOK))}; {script}"]
        result = subprocess.run(argv, env=full, capture_output=True, text=True, stdin=subprocess.DEVNULL)
        return result

    def calls(self):
        return self.log.read_text().splitlines()

    def test_dnf_goes_to_nizho_dev(self):
        self.bash("dnf install gcc-c++")
        self.assertEqual(self.calls(), ["nizho-dev dnf install gcc-c++"])

    def test_dnf5_and_yum_go_to_nizho_dev(self):
        self.bash("dnf5 install a; yum search z")
        self.assertEqual(self.calls(), ["nizho-dev dnf install a", "nizho-dev dnf search z"])

    def test_sudo_dnf_goes_to_nizho_dev_and_never_to_sudo(self):
        self.bash("sudo dnf install x; sudo dnf5 remove y; sudo yum search z")
        self.assertEqual(self.calls(), ["nizho-dev dnf install x", "nizho-dev dnf remove y",
                                        "nizho-dev dnf search z"])

    def test_other_sudo_commands_reach_the_real_sudo(self):
        self.bash("sudo ls /root; sudo")
        self.assertEqual(self.calls(), ["sudo ls /root", "sudo "])

    def test_sudo_options_are_not_parsed(self):
        self.bash("sudo -E dnf install x")
        self.assertEqual(self.calls(), ["sudo -E dnf install x"])

    def test_the_escapes_reach_the_real_dnf(self):
        self.bash(f"command dnf a; env dnf b; {self.bin}/dnf c")
        self.assertEqual(self.calls(), ["dnf a", "dnf b", "dnf c"])

    def test_unset_removes_the_functions(self):
        self.bash("unset -f dnf; dnf a")
        self.assertEqual(self.calls(), ["dnf a"])

    def test_exit_status_passes_through(self):
        self.assertEqual(self.bash("dnf install x", FAKE_EXIT="3").returncode, 3)
        self.assertEqual(self.bash("sudo dnf install x", FAKE_EXIT="3").returncode, 3)
        self.assertEqual(self.bash("dnf install x").returncode, 0)

    def test_a_script_or_non_interactive_shell_gets_the_real_dnf(self):
        result = self.bash("dnf install x; type dnf", interactive=False)
        self.assertEqual(self.calls(), ["dnf install x"])
        self.assertIn(f"{self.bin}/dnf", result.stdout)

    def test_no_functions_inside_a_container(self):
        mark = self.dir / "containerenv"
        mark.write_text("")
        result = self.bash("type -t dnf sudo", NIZHO_DNF_MARKS=f"{self.dir}/none:{mark}")
        self.assertEqual(result.stdout.split(), ["file", "file"])

    def test_no_functions_with_nizho_dnf_host(self):
        self.assertEqual(self.bash("type -t dnf sudo", NIZHO_DNF="host").stdout.split(), ["file", "file"])

    def test_no_functions_without_nizho_dev(self):
        self.assertEqual(self.bash("type -t dnf sudo", path=self.bare).stdout.split(), ["file", "file"])

    def test_the_default_markers_are_the_container_files(self):
        self.assertIn("/run/.containerenv:/run/.toolboxenv", HOOK.read_text())

    def test_sourcing_under_set_u_is_quiet_and_works(self):
        for script in ("set -u; source HOOK; dnf install x; sudo ls; sudo", "set -eu; source HOOK; sudo dnf remove y"):
            self.log.write_text("")
            result = subprocess.run(
                ["bash", "--norc", "--noprofile", "-i", "-c", script.replace("HOOK", shlex.quote(str(HOOK)))],
                env={"PATH": f"{self.bin}:/usr/bin:/bin", "HOME": str(self.dir), "FAKE_LOG": str(self.log),
                     "NIZHO_DNF_MARKS": str(self.dir / "none")},
                capture_output=True, text=True, stdin=subprocess.DEVNULL)
            self.assertEqual(result.returncode, 0, result.stderr)
            self.assertNotIn("unbound", result.stderr)
            self.assertTrue(self.calls())

    def test_the_hook_leaves_no_variables_behind(self):
        result = self.bash("compgen -v | grep -c nizho_dnf")
        self.assertEqual(result.stdout.strip(), "0")

    def test_sh_sourcing_it_returns_quietly(self):
        result = subprocess.run(["sh", "-c", f". {shlex.quote(str(HOOK))}"], env={"PATH": f"{self.bin}:/usr/bin:/bin"},
                                capture_output=True, text=True)
        self.assertEqual((result.returncode, result.stdout, result.stderr), (0, "", ""))

    def test_the_file_is_not_executable_and_parses(self):
        self.assertFalse(os.access(HOOK, os.X_OK))
        self.assertEqual(subprocess.run(["bash", "-n", str(HOOK)]).returncode, 0)


if __name__ == "__main__":
    unittest.main()
