#!/usr/bin/env python3
"""Test system/profile.d/nizho-python.sh with fake python, pip, distrobox and podman, offline.

    python3 -I scripts/test-python-hook.py
"""
import os
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
HOOK = ROOT / "system" / "profile.d" / "nizho-python.sh"
FAKE = '#!/bin/sh\nprintf \'%s\\n\' "NAME $*" >> "$FAKE_LOG"\nexit "${FAKE_EXIT:-0}"\n'


class HookTest(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.dir = Path(tmp.name)
        self.home = self.dir / "home"
        self.bin = self.dir / "bin"
        for folder in (self.bin, self.home / ".local/bin", self.home / ".local/state/nizho-dev"):
            folder.mkdir(parents=True)
        for name in ("nizho-dev", "distrobox"):
            self.fake(self.bin / name, name)
        # The container exists unless FAKE_NO_CONTAINER is set.
        self.fake(self.bin / "podman", "podman", '#!/bin/sh\n[ -z "$FAKE_NO_CONTAINER" ]\n')
        self.log = self.dir / "log"
        self.log.write_text("")
        self.installed()

    def fake(self, path, name, body=FAKE):
        path.write_text(body.replace("NAME", name))
        path.chmod(0o755)

    def installed(self):
        (self.home / ".local/state/nizho-dev/python-in-container").touch()

    def bash(self, script, interactive=True, path=None, **env):
        # The system's python3 and pip are not on this PATH, so a fall-through reaches nothing or a fake.
        full = {"PATH": path or str(self.bin), "HOME": str(self.home), "FAKE_LOG": str(self.log),
                "NIZHO_PYTHON_MARKS": str(self.dir / "no-such-file")}
        full.update(env)
        argv = ["/bin/bash", "--norc", "--noprofile"] + (["-i"] if interactive else []) + [
            "-c", f"source '{HOOK}'; {script}"]
        return subprocess.run(argv, env=full, capture_output=True, text=True, stdin=subprocess.DEVNULL)

    def calls(self):
        return self.log.read_text().splitlines()

    def host(self, *names):
        for name in names:
            self.fake(self.bin / name, f"host-{name}")

    def test_all_four_go_to_the_same_python_in_the_container(self):
        self.bash("python -V; python3 -m venv .v; pip install 'a b'; pip3 list")
        self.assertEqual(self.calls(), ["distrobox enter nizho-dev -- python3 -V",
                                        "distrobox enter nizho-dev -- python3 -m venv .v",
                                        "distrobox enter nizho-dev -- python3 -m pip install a b",
                                        "distrobox enter nizho-dev -- python3 -m pip list"])

    def test_the_exit_status_comes_back(self):
        self.assertEqual(self.bash("pip install x", FAKE_EXIT="7").returncode, 7)

    def test_before_the_language_is_installed_nothing_changes(self):
        (self.home / ".local/state/nizho-dev/python-in-container").unlink()
        self.host("python3", "pip")
        self.bash("python3 a; pip b")
        self.assertEqual(self.calls(), ["host-python3 a", "host-pip b"])

    def test_a_virtual_environment_wins(self):
        self.host("python", "pip")
        self.bash("python a; pip b", VIRTUAL_ENV="/somewhere")
        self.assertEqual(self.calls(), ["host-python a", "host-pip b"])

    def test_the_users_own_python_first_on_path_wins(self):
        shims = self.dir / "shims"
        shims.mkdir()
        self.fake(shims / "python3", "pyenv")
        self.bash("python3 a", path=f"{shims}:{self.bin}")
        self.assertEqual(self.calls(), ["pyenv a"])

    def test_a_pip_that_pip_installed_in_local_bin_still_goes_to_the_container(self):
        local = self.home / ".local/bin"
        self.fake(local / "pip", "local-pip")
        self.bash("pip list", path=f"{local}:{self.bin}")
        self.assertEqual(self.calls(), ["distrobox enter nizho-dev -- python3 -m pip list"])

    def test_no_container_means_the_system_programs(self):
        self.host("python3")
        self.bash("python3 a", FAKE_NO_CONTAINER="1")
        self.assertEqual(self.calls(), ["host-python3 a"])

    def test_command_reaches_the_system_python(self):
        self.host("python3")
        self.bash("command python3 a")
        self.assertEqual(self.calls(), ["host-python3 a"])

    def test_scripts_the_opt_out_and_containers_get_no_functions(self):
        marker = self.dir / "containerenv"
        marker.touch()
        for kwargs in ({"interactive": False}, {"NIZHO_PYTHON": "host"}, {"NIZHO_PYTHON_MARKS": str(marker)}):
            out = self.bash("type -t python python3 pip pip3 || true", **kwargs).stdout
            self.assertNotIn("function", out, kwargs)

    def test_scripts_run_by_env_never_see_the_functions(self):
        self.host("python3")
        self.bash("/bin/sh -c 'python3 from-a-script'")
        self.assertEqual(self.calls(), ["host-python3 from-a-script"])


if __name__ == "__main__":
    if os.geteuid() == 0:
        sys.exit("run this as a normal user")
    unittest.main()
