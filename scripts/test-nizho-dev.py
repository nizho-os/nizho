#!/usr/bin/env python3
"""Test system/nizho-dev with a fake distrobox and a fake podman, offline.

    python3 -I scripts/test-nizho-dev.py

The fakes only write their argument lists to a log file. Real distrobox and podman are never called.
"""
import json
import os
import stat
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
SCRIPT = ROOT / "system" / "nizho-dev"

CREATE = ["distrobox", "create", "--yes", "--no-entry", "--name", "nizho-dev",
          "--image", "registry.fedoraproject.org/fedora-toolbox:44"]

# The fakes use only shell built-ins. FAKE_FAIL names the distrobox verb that should fail.
FAKE_DISTROBOX = """#!/bin/sh
printf '%s\\n' "distrobox $*" >> "$FAKE_LOG"
case "$FAKE_FAIL" in
  "$1") echo "fake: $1 failed" >&2; exit 1;;
esac
if [ "$1" = create ]; then : > "$FAKE_DIR/container"; fi
exit 0
"""
FAKE_PODMAN = """#!/bin/sh
printf '%s\\n' "podman $*" >> "$FAKE_LOG"
if [ "$1 $2 $3" = "container exists nizho-dev" ]; then
  [ -e "$FAKE_DIR/container" ] && exit 0
  exit 1
fi
exit 0
"""


class Env:
    def __init__(self, test):
        self.tmp = tempfile.TemporaryDirectory()
        test.addCleanup(self.tmp.cleanup)
        self.dir = Path(self.tmp.name)
        self.home = self.dir / "home"
        self.home.mkdir()
        self.bin = self.dir / "fakes"
        self.bin.mkdir()
        self.hostbin = self.dir / "hostbin"
        self.hostbin.mkdir()
        self.log = self.dir / "log"
        self.log.write_text("")
        for name, body in (("distrobox", FAKE_DISTROBOX), ("podman", FAKE_PODMAN)):
            (self.bin / name).write_text(body)
            (self.bin / name).chmod(0o755)
        self.extra = {}

    def host_has(self, name):
        path = self.hostbin / name
        path.write_text("#!/bin/sh\n")
        path.chmod(0o755)

    def run(self, *args, **extra):
        env = {"PATH": f"{self.bin}:{self.hostbin}", "HOME": str(self.home), "FAKE_LOG": str(self.log),
               "FAKE_DIR": str(self.dir), "NIZHO_DEV_FREE_BYTES": str(50 * 1024 ** 3),
               "NIZHO_DEV_CONTAINER_MARKS": str(self.dir / "no-such-file")}
        env.update(self.extra)
        env.update(extra)
        env = {k: v for k, v in env.items() if v is not None}
        return subprocess.run([sys.executable, "-I", str(SCRIPT), *args], env=env, capture_output=True,
                              text=True, stdin=subprocess.DEVNULL)

    def calls(self):
        return [line.replace(str(self.bin) + "/", "") for line in self.log.read_text().splitlines()]

    def state(self):
        return json.loads((self.home / ".local/state/nizho-dev/state.json").read_text())


class SetupTest(unittest.TestCase):
    def setUp(self):
        self.env = Env(self)

    def test_create_uses_the_exact_arguments(self):
        result = self.env.run("setup")
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertIn(" ".join(CREATE), self.env.calls())

    def test_installs_git_inside_the_container_only(self):
        self.env.run("setup")
        self.assertIn("distrobox enter nizho-dev -- sudo -n dnf install -y git-core", self.env.calls())
        # The only sudo is inside the container; nothing ran sudo on the host.
        for call in self.env.calls():
            self.assertTrue(call.startswith(("distrobox", "podman")), call)

    def test_git_is_exported_when_the_host_has_none(self):
        self.env.run("setup")
        export = f"distrobox enter nizho-dev -- distrobox-export --bin /usr/bin/git --export-path {self.env.home}/.local/bin"
        self.assertIn(export, self.env.calls())
        self.assertEqual(self.env.state()["commands"]["base"], ["git"])

    def test_git_is_not_exported_when_the_host_has_it(self):
        self.env.host_has("git")
        self.env.run("setup")
        self.assertFalse([c for c in self.env.calls() if "distrobox-export" in c])
        self.assertEqual(self.env.state()["commands"]["base"], [])

    def test_a_git_in_local_bin_does_not_count_as_the_host_having_git(self):
        local = self.env.home / ".local" / "bin"
        local.mkdir(parents=True)
        (local / "git").write_text("#!/bin/sh\n")
        (local / "git").chmod(0o755)
        self.env.run("setup", PATH=f"{self.env.bin}:{local}")
        self.assertTrue([c for c in self.env.calls() if "distrobox-export" in c])

    def test_setup_twice_makes_the_container_once(self):
        self.assertEqual(self.env.run("setup").returncode, 0)
        before = self.env.calls()
        again = self.env.run("setup", "--progress")
        self.assertEqual(again.returncode, 0)
        self.assertEqual(len([c for c in self.env.calls() if c.startswith("distrobox create")]), 1)
        self.assertEqual(self.env.calls()[len(before):], ["podman container exists nizho-dev"])
        self.assertIn("progress: done ", again.stdout)

    def test_progress_lines(self):
        result = self.env.run("setup", "--progress")
        lines = [l for l in result.stdout.splitlines() if l.startswith("progress: ")]
        stages = [l.split()[1] for l in lines]
        self.assertEqual(stages, ["image", "create", "packages", "export", "done"])
        for line in lines:
            self.assertGreater(len(line.split(maxsplit=2)), 2, line)

    def test_no_progress_lines_without_the_flag(self):
        self.assertNotIn("progress:", self.env.run("setup").stdout)

    def test_create_failure_ends_with_one_plain_stderr_line_and_no_state(self):
        result = self.env.run("setup", FAKE_FAIL="create")
        self.assertEqual(result.returncode, 1)
        last = result.stderr.strip().splitlines()[-1]
        self.assertTrue(last.startswith("The developer container could not be made."), last)
        self.assertNotIn("fake:", result.stderr)
        self.assertFalse((self.env.home / ".local/state/nizho-dev/state.json").exists())

    def test_failed_package_install_writes_no_state(self):
        result = self.env.run("setup", FAKE_FAIL="enter")
        self.assertEqual(result.returncode, 1)
        self.assertFalse((self.env.home / ".local/state/nizho-dev/state.json").exists())

    def test_not_enough_space_stops_before_creating(self):
        result = self.env.run("setup", NIZHO_DEV_FREE_BYTES=str(1024 ** 3))
        self.assertEqual(result.returncode, 1)
        self.assertIn("enough free disk space", result.stderr)
        self.assertFalse([c for c in self.env.calls() if c.startswith("distrobox")])

    def test_missing_distrobox_is_explained(self):
        (self.env.bin / "distrobox").unlink()
        result = self.env.run("setup")
        self.assertEqual(result.returncode, 1)
        self.assertIn("distrobox is missing", result.stderr)


class RefusalTest(unittest.TestCase):
    def setUp(self):
        self.env = Env(self)

    def test_refuses_root(self):
        result = self.env.run("setup", NIZHO_DEV_EUID="0")
        self.assertEqual(result.returncode, 1)
        self.assertIn("without sudo or root", result.stderr)
        self.assertEqual(self.env.calls(), [])

    def test_refuses_inside_a_container(self):
        mark = self.env.dir / "containerenv"
        mark.write_text("")
        result = self.env.run("setup", NIZHO_DEV_CONTAINER_MARKS=f"{self.env.dir}/none:{mark}")
        self.assertEqual(result.returncode, 1)
        self.assertIn("not inside a container", result.stderr)
        self.assertEqual(self.env.calls(), [])


class StatusTest(unittest.TestCase):
    def setUp(self):
        self.env = Env(self)

    def test_missing_container_is_empty_and_exits_zero(self):
        result = self.env.run("status", "--json")
        self.assertEqual(result.returncode, 0)
        self.assertEqual(json.loads(result.stdout),
                         {"container": "missing", "languages": [], "vscode": False, "commands": {}})

    def test_present_after_setup(self):
        self.env.run("setup")
        data = json.loads(self.env.run("status", "--json").stdout)
        self.assertEqual(data["container"], "present")
        self.assertEqual(data["commands"], {"base": ["git"]})
        self.assertEqual(data["languages"], [])
        self.assertIs(data["vscode"], False)

    def test_state_is_ignored_when_the_container_is_gone(self):
        self.env.run("setup")
        (self.env.dir / "container").unlink()
        data = json.loads(self.env.run("status", "--json").stdout)
        self.assertEqual(data, {"container": "missing", "languages": [], "vscode": False, "commands": {}})

    def test_broken_state_file_counts_as_empty(self):
        self.env.run("setup")
        (self.env.home / ".local/state/nizho-dev/state.json").write_text("{not json")
        data = json.loads(self.env.run("status", "--json").stdout)
        self.assertEqual(data["container"], "present")
        self.assertEqual(data["commands"], {})

    def test_no_podman_means_missing(self):
        (self.env.bin / "podman").unlink()
        data = json.loads(self.env.run("status", "--json").stdout)
        self.assertEqual(data["container"], "missing")


class ArgumentsTest(unittest.TestCase):
    def setUp(self):
        self.env = Env(self)

    def test_bad_arguments_exit_two(self):
        for args in ([], ["frobnicate"], ["status", "--nope"], ["setup", "extra"]):
            self.assertEqual(self.env.run(*args).returncode, 2, args)
        self.assertEqual(self.env.calls(), [])

    def test_script_is_executable(self):
        self.assertTrue(SCRIPT.stat().st_mode & stat.S_IXUSR)


if __name__ == "__main__":
    unittest.main()
