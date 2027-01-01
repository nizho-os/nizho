#!/usr/bin/env python3
"""Test system/nizho-dev with a fake distrobox and a fake podman, offline.

    python3 -I scripts/test-nizho-dev.py

The fakes only write their argument lists to a log file. Real distrobox and podman are never called.
"""
import fcntl
import importlib.machinery
import importlib.util
import json
import os
import pty
import re
import shlex
import shutil
import signal
import socket
import stat
import subprocess
import sys
import tempfile
import time
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
SCRIPT = ROOT / "system" / "nizho-dev"

CREATE = ["distrobox", "create", "--yes", "--no-entry", "--name", "nizho-dev",
          "--image", "registry.fedoraproject.org/fedora-toolbox:44", "--additional-packages", "host-spawn", "--pre-init-hooks",
          "mkdir -p /usr/local/bin; echo "
          "IyEvYmluL3NoCiMgbWFkZSBieSBuaXpoby1kZXY6IEZlZG9yYSdzIGhvc3Qtc3Bhd24sIHdpdGggYSB2ZXJzaW9uIHRoYXQgZGlzdHJvYm94IHVuZGVyc3Rhb"
          "mRzClsgIiQxIiA9IC0tdmVyc2lvbiBdICYmIGV4ZWMgZWNobyB2MS42LjIKZXhlYyAvdXNyL2Jpbi9ob3N0LXNwYXduICIkQCIK"
          " | base64 -d > /usr/local/bin/host-spawn; chmod 755 /usr/local/bin/host-spawn"]

# The fakes use shell built-ins (and `sleep` for the hang test). FAKE_FAIL names the distrobox verb that should fail.
FAKE_DISTROBOX = """#!/bin/sh
printf '%s\\n' "distrobox $*" >> "$FAKE_LOG"
if [ -n "$FAKE_HANG" ] && { [ "$FAKE_HANG" = "$1" ] || [ "$FAKE_HANG" = any ]; }; then
  sleep 300 &
  echo $! > "$FAKE_DIR/grandchild"
  wait
fi
if [ -n "$FAKE_SAYS" ] && [ "$FAKE_FAIL" != "" ]; then case "$FAKE_FAIL $*" in "$1 "*|"dnf "*"dnf $FAKE_FAIL_DNF"*) printf '%s\\n' "$FAKE_SAYS";; esac; fi
case "$FAKE_FAIL" in
  "$1") echo "fake: $1 failed" >&2; exit 1;;
  "dnf") case "$*" in *"dnf $FAKE_FAIL_DNF"*) echo "fake: dnf failed" >&2; exit 1;; esac;;
esac
if [ "$1" = create ]; then : > "$FAKE_DIR/container"; fi
gone=""
if [ -e "$FAKE_DIR/gone" ]; then while IFS= read -r l; do gone="$gone $l"; done < "$FAKE_DIR/gone"; fi
wp=""; last=""; prevw=""
for a in "$@"; do
  [ "$prevw" = --whatprovides ] && wp=$a
  prevw=$a; last=$a
done
case "$*" in *"dnf remove -y "*) printf '%s\\n' "$last" >> "$FAKE_DIR/gone";; esac
case "$*" in
  *"sh -c "*)
    for a in "$@"; do
      case $a in
        bin:*) n=${a#bin:}; case "$gone " in *" $n "*) echo "no $a";; *) echo "ok $a";; esac;;
        pkg:*) n=${a#pkg:}; case " $FAKE_NOPROVIDE$gone " in *" $n "*) echo "no $a";; *) echo "ok $a";; esac;;
      esac
    done
    exit 0;;
esac
case "$*" in
  *"test -s "*) [ -n "$FAKE_EMPTY_REPO" ] && exit 1; exit 0;;
  *"test -e /usr/bin/"*) case "$gone " in *" ${last##*/} "*) exit 1;; esac; exit 0;;
  *"rpm -q --whatprovides"*) [ "$FAKE_KEEP" = "$wp" ] || case " $FAKE_NOPROVIDE$gone " in *" $wp "*) exit 1;; esac; printf '%s\\n' "${FAKE_PROVIDES:-$wp}"; exit 0;;
  *"rpm -q "*) case " $FAKE_INSTALLED " in *" $last "*) printf '%s\\n' "$last-1.0"; exit 0;; esac; exit 1;;
esac
case "$*" in
  *"rpm -ql "*) if [ -e "$FAKE_DIR/rpmql" ]; then while IFS= read -r l; do printf '%s\\n' "$l"; done < "$FAKE_DIR/rpmql"; fi;;
  *"rpm -qp "*) printf '%s\\n' "$FAKE_RPM_NAME";;
esac
prev=""; b=""; p=""; app=""
for a in "$@"; do
  case "$prev" in
    --bin) b=${a##*/};;
    --export-path) p=$a;;
  esac
  prev=$a
done
if [ -n "$b" ] && [ -n "$p" ]; then printf '# distrobox_binary\\n# name: nizho-dev\\n' > "$p/$b"; fi
exit 0
"""
# A container whose files are in $FAKE_DIR/box. dnf there finds "foo" only when a source file or an address brings it.
FAKE_BOX = """#!/bin/sh
printf '%s\\n' "distrobox $*" >> "$FAKE_LOG"
box="$FAKE_DIR/box"
[ "$1" = create ] && { : > "$FAKE_DIR/container"; exit 0; }
shift 4
case "$*" in
  "sudo -n sh -c mkdir"*) ;;
  "sh -c "*) cd "$box/etc/yum.repos.d" && exec sh -c "$3" ;;
  *"repoquery --installed"*) [ -n "$FAKE_FROM_FAILS" ] && exit 1; printf '%s\\n' fedora ${FAKE_FROM-foo} ;;
  "sudo -n sh -c "*) exec sh -c "$5" sh "$box$7";;
  "sudo -n rm -f "*) shift 4; for f in "$@"; do rm -f "$box$f"; done;;
  curl*) [ -z "$FAKE_CURL_SAYS" ] || echo "$FAKE_CURL_SAYS"
    while [ "$1" != -o ]; do shift; done; printf '\\355\\253\\356\\333' > "$2"; exit "${FAKE_CURL:-0}";;
  *"dnf install -y git-core"*|*"dnf install -y /"*) ;;
  *"dnf install -y"*) for f in "$box"/etc/yum.repos.d/*; do [ -e "$f" ] && [ -z "$FAKE_NEVER" ] && exit 0; done
    if [ "$LC_ALL" = C.UTF-8 ]; then echo "No match for argument: foo"; else echo "Keine Übereinstimmung für Argument: foo"; fi; exit 1;;
  *"rpm -qp "*) echo foo;;
esac
"""
FAKE_PKEXEC = """#!/bin/sh
printf '%s\\n' "pkexec $*" >> "$FAKE_LOG"
if [ -n "$FAKE_PKEXEC_READ" ]; then
  IFS= read -r line
  printf '%s\\n' "stdin=$line" >> "$FAKE_LOG"
  read -r _ _ _ _ _ mysession _ < /proc/$$/stat
  read -r _ _ _ _ _ parentsession _ < /proc/$PPID/stat
  printf '%s\\n' "sessions=$mysession,$parentsession" >> "$FAKE_LOG"
fi
exit "${FAKE_PKEXEC_EXIT:-0}"
"""
FAKE_RPMOSTREE = """#!/bin/sh
printf '%s\\n' "rpm-ostree $*" >> "$FAKE_LOG"
[ -e "$FAKE_DIR/rpmostree.json" ] || exit 1
while IFS= read -r l; do printf '%s\\n' "$l"; done < "$FAKE_DIR/rpmostree.json"
"""
FAKE_PODMAN = """#!/bin/sh
printf '%s\\n' "podman $*" >> "$FAKE_LOG"
if [ -n "$FAKE_PODMAN_SAYS" ]; then printf '%b\\n' "$FAKE_PODMAN_SAYS" >&2; [ -n "$FAKE_PODMAN_EXIT" ] && exit "$FAKE_PODMAN_EXIT"; fi
if [ "$1 $2 $3" = "container exists nizho-dev" ]; then
  [ -e "$FAKE_DIR/container" ] && exit 0
  exit 1
fi
exit 0
"""


FAKE_SYSTEMCTL = """#!/bin/sh
printf '%s\\n' "systemctl $*" >> "$FAKE_LOG"
exit "${FAKE_SYSTEMCTL_EXIT:-0}"
"""


NO_SYSTEM = {"packages": [], "after_restart": [], "source": "record"}


BASE = "git-core host-spawn libwayland-cursor libwayland-egl libglvnd-egl"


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
        os.symlink(shutil.which("sleep"), self.hostbin / "sleep")
        self.log = self.dir / "log"
        self.log.write_text("")
        for name, body in (("distrobox", FAKE_DISTROBOX), ("podman", FAKE_PODMAN), ("pkexec", FAKE_PKEXEC),
                           ("rpm-ostree", FAKE_RPMOSTREE), ("systemctl", FAKE_SYSTEMCTL)):
            (self.bin / name).write_text(body)
            (self.bin / name).chmod(0o755)
        self.extra = {}

    def host_has(self, name):
        path = self.hostbin / name
        path.write_text("#!/bin/sh\n")
        path.chmod(0o755)

    def environ(self, **extra):
        env = {"PATH": f"{self.bin}:{self.hostbin}", "HOME": str(self.home), "FAKE_LOG": str(self.log),
               "FAKE_DIR": str(self.dir), "NIZHO_DEV_FREE_BYTES": str(50 * 1024 ** 3),
               "NIZHO_DEV_CONTAINER_MARKS": str(self.dir / "no-such-file"),
               "NIZHO_DEV_OS_RELEASE": str(self.dir / "os-release"),
               "XDG_DATA_DIRS": str(self.dir / "share"), "XDG_CONFIG_DIRS": str(self.dir / "xdg"),
               # Stands for the root helper being there; it is only looked at.
               "NIZHO_DEV_SYSTEM_HELPER": "/bin/sh"}
        env.update(self.extra)
        env.update(extra)
        return {k: v for k, v in env.items() if v is not None}

    def run(self, *args, timeout=None, **extra):
        return subprocess.run([sys.executable, "-I", str(SCRIPT), *args], env=self.environ(**extra), capture_output=True,
                              text=True, stdin=subprocess.DEVNULL, timeout=timeout)

    def start(self, *args):
        env = {"PATH": f"{self.bin}:{self.hostbin}", "HOME": str(self.home), "FAKE_LOG": str(self.log), "FAKE_DIR": str(self.dir),
               "NIZHO_DEV_CONTAINER_MARKS": str(self.dir / "no-such-file")}
        return subprocess.Popen([sys.executable, "-I", str(SCRIPT), *args], env=env, stdin=subprocess.DEVNULL,
                                stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True)

    def calls(self):
        return [line.replace(str(self.bin) + "/", "") for line in self.log.read_text().splitlines()]

    def state(self):
        return json.loads((self.home / ".local/state/nizho-dev/state.json").read_text())


class SetupTest(unittest.TestCase):
    def setUp(self):
        self.env = Env(self)

    CHDIR = "cannot chdir to /var/roothome: Permission denied"

    def test_podman_that_fails_is_not_taken_for_no_container(self):
        # podman ends with 1 for "no such container" and also when it cannot open the folder it was started in.
        self.env.run("lang", "go")
        before = self.env.state()
        for code in ("1", "125"):
            for command in (["list"], ["status"], ["status", "--json"], ["setup"], ["lang", "rust"], ["dnf", "remove", "golang"], ["containers", "off"]):
                with self.subTest(code=code, command=command):
                    result = self.env.run(*command, FAKE_PODMAN_SAYS=self.CHDIR, FAKE_PODMAN_EXIT=code)
                    self.assertEqual(result.returncode, 1, result.stdout)
                    self.assertEqual(result.stderr.strip().splitlines()[-1], "podman failed: " + self.CHDIR)
                    self.assertNotIn("Nothing", result.stdout)
        self.assertEqual(self.env.state(), before)

    def test_a_warning_of_podman_does_not_count_as_a_failure(self):
        for warning in ('time="2026-12-30T00:00:00+05:30" level=warning msg="The cgroupv2 manager is set to systemd"', "WARN[0000] something"):
            with self.subTest(warning):
                result = self.env.run("status", "--json", FAKE_PODMAN_SAYS=warning)
                self.assertEqual(result.returncode, 0, result.stderr)
                self.assertEqual(json.loads(result.stdout)["container"], "missing")

    def test_create_uses_the_exact_arguments(self):
        result = self.env.run("setup")
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertIn(" ".join(CREATE), self.env.calls())

    def test_a_new_container_has_the_release_of_the_system(self):
        for text, want in (("ID=fedora\nVERSION_ID=45\n", "45"), ('ID="fedora"\nVERSION_ID="46"\n', "46"),
                           ("ID=fedora\nVERSION_ID=rawhide\n", "44"), ("ID=other\nVERSION_ID=12\n", "44")):
            with self.subTest(text=text):
                env = Env(self)
                (env.dir / "os-release").write_text(text)
                self.assertEqual(env.run("setup").returncode, 0)
                self.assertIn(" ".join(CREATE).replace("fedora-toolbox:44", "fedora-toolbox:" + want), env.calls())

    def test_installs_git_inside_the_container_only(self):
        self.env.run("setup")
        self.assertIn("distrobox enter --no-tty nizho-dev -- sudo -n dnf install -y " + BASE, self.env.calls())
        # The only sudo is inside the container; nothing ran sudo on the host.
        for call in self.env.calls():
            self.assertTrue(call.startswith(("distrobox", "podman")), call)

    def test_git_is_exported_when_the_host_has_none(self):
        self.env.run("setup")
        export = f"distrobox enter --no-tty nizho-dev -- distrobox-export --bin /usr/bin/git --export-path {self.env.home}/.local/bin"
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
        self.assertEqual(stages, ["image", "create", "create", "packages", "export", "done"])
        for line in lines:
            self.assertGreater(len(line.split(maxsplit=2)), 2, line)

    def test_no_progress_lines_without_the_flag(self):
        self.assertNotIn("progress:", self.env.run("setup").stdout)

    def test_create_failure_ends_with_one_plain_stderr_line_and_no_state(self):
        result = self.env.run("setup", FAKE_FAIL="create")
        self.assertEqual(result.returncode, 1)
        last = result.stderr.strip().splitlines()[-1]
        self.assertTrue(last.startswith("Could not make the developer container."), last)
        self.assertNotIn("fake:", result.stderr)
        self.assertFalse((self.env.home / ".local/state/nizho-dev/state.json").exists())

    def test_failed_package_install_writes_no_state(self):
        result = self.env.run("setup", FAKE_FAIL="enter")
        self.assertEqual(result.returncode, 1)
        self.assertFalse((self.env.home / ".local/state/nizho-dev/state.json").exists())

    def test_not_enough_space_stops_before_creating(self):
        result = self.env.run("setup", NIZHO_DEV_FREE_BYTES=str(1024 ** 3))
        self.assertEqual(result.returncode, 4)
        self.assertIn("Not enough disk space for the developer container: 4.0 GB needed, 1.0 GB free.", result.stderr)
        self.assertFalse([c for c in self.env.calls() if c.startswith("distrobox")])

    def test_missing_distrobox_is_explained(self):
        (self.env.bin / "distrobox").unlink()
        result = self.env.run("setup")
        self.assertEqual(result.returncode, 1)
        self.assertIn("distrobox is missing", result.stderr)


class HostSpawnTest(unittest.TestCase):
    """distrobox gets its own host-spawn from GitHub unless `host-spawn --version` is new enough by `sort -V`."""

    def test_the_hook_passes_both_evals_of_distrobox_and_satisfies_its_check(self):
        hook = CREATE[-1]
        self.assertNotRegex(hook, r"""["'$`\\\\]""")
        with tempfile.TemporaryDirectory() as folder:
            there = hook.replace("/usr/local/bin", folder)
            # distrobox-create prints --pre-init-hooks "HOOK" into a command it evals; distrobox-init evals what it got.
            subprocess.run(["sh", "-ec", """h=$1; eval "set -- \\"$h\\""; eval $1""", "sh", there], check=True)
            script = Path(folder, "host-spawn")
            said = subprocess.run([script, "--version"], capture_output=True, text=True).stdout
            self.assertEqual(subprocess.run(["sort", "-V"], input=f"v1.6.0\n{said}", capture_output=True, text=True).stdout.split()[0], "v1.6.0")
            self.assertIn('exec /usr/bin/host-spawn "$@"', script.read_text())


    def test_the_image_build_warns_when_distrobox_asks_for_a_newer_one(self):
        image = (ROOT / "Containerfile").read_text()
        check = re.search(r"^RUN (asked=.*?[^\\])$", image, re.M | re.S)[1].replace("/usr/bin/nizho-dev", shlex.quote(str(SCRIPT)))
        self.assertGreater(image.index("RUN asked="), image.index("\nCOPY --from=files / /"), "nizho-dev is not in the image before that")
        with tempfile.TemporaryDirectory() as folder:
            file = Path(folder, "distrobox-host-exec")
            for line, warns in (('host_spawn_version="v1.6.0"', False), ('host_spawn_version="v1.6.2"', False),
                                ('host_spawn_version="v1.6.10"', True), ('host_spawn_version="v2.0.0"', True), ("something else", True)):
                file.write_text(f"#!/bin/sh\n{line}\n")
                with self.subTest(line):
                    result = subprocess.run(["sh", "-c", check.replace("/usr/bin/distrobox-host-exec", str(file))], capture_output=True, text=True)
                    self.assertEqual(result.returncode, 0, "no part of ours stops the build: " + result.stdout + result.stderr)
                    self.assertEqual("::warning::" in result.stdout, warns, result.stdout)


class ReasonTest(unittest.TestCase):
    """Exit codes and last lines that App Library shows."""
    DNF = (">>> Curl error (6): Could not resolve hostname for https://mirrors.fedoraproject.org/metalink?repo=fedora-44&arch=x86_64 "
           "[Could not resolve host: mirrors.fedoraproject.org]")
    PODMAN = 'Get "https://registry.fedoraproject.org/v2/": dial tcp: lookup registry.fedoraproject.org: no such host'
    FULL = ">>> Zchunk error: Error writing data: No space left on device"

    def setUp(self):
        self.env = Env(self)

    def check(self, code, line, *command, **more):
        result = self.env.run(*command, NIZHO_DEV_FREE_BYTES=str(5 * 1024 ** 3), **more)
        self.assertEqual((result.returncode, result.stderr.strip().splitlines()[-1]), (code, line), result.stdout)

    NO_NET = "The download servers could not be reached. Check the internet connection."
    NO_ROOM = "Not enough disk space: 5.0 GB free."

    def test_no_internet_for_the_container(self):
        self.check(5, self.NO_NET, "add", "foo", FAKE_FAIL="create", FAKE_SAYS=self.PODMAN)

    def test_no_internet_and_no_space_for_a_package(self):
        self.env.run("setup")
        for command in (["add", "foo"], ["dnf", "install", "foo"]):
            fail = {"FAKE_FAIL": "dnf", "FAKE_FAIL_DNF": "install -y foo"}
            self.check(5, self.NO_NET, *command, FAKE_SAYS=self.DNF, **fail)
            self.check(4, self.NO_ROOM, *command, FAKE_SAYS=self.FULL, **fail)
            self.check(4, self.NO_ROOM, *command, FAKE_SAYS="  - At least 21MB more space needed on the / filesystem.", **fail)
            self.check(4, self.NO_ROOM, *command, FAKE_SAYS="  - installing package a needs 21MB more space on the / filesystem", **fail)
        self.check(5, self.NO_NET, "update", FAKE_FAIL="dnf", FAKE_FAIL_DNF="upgrade", FAKE_SAYS=self.DNF)
        self.check(5, self.NO_NET, "lang", "go", FAKE_FAIL="dnf", FAKE_FAIL_DNF="install", FAKE_SAYS=self.DNF)

    def test_a_slow_mirror_before_another_fault_is_not_the_fault(self):
        self.env.run("setup")
        mirror = ">>> Curl error (28): Timeout was reached for https://a.org/x"
        for said, line in ((f"{mirror}\nFailed to resolve the transaction:\nProblem: conflicting requests",
                            "Could not add the packages. Check the names, the network and free disk space."),
                           (f"{mirror}\nTransaction failed: Signature verification failed.",
                            "Nothing was installed: the signature of a package could not be confirmed.")):
            self.check(1, line, "add", "foo", FAKE_FAIL="dnf", FAKE_FAIL_DNF="install -y foo", FAKE_SAYS=said)

    def test_a_wrong_name_is_not_called_a_network_fault(self):
        self.env.run("setup")
        said = "Curl error (6): x\nNo match for argument: foo"
        self.check(1, "Could not add the packages. Check the names, the network and free disk space.", "add", "foo",
                   FAKE_FAIL="dnf", FAKE_FAIL_DNF="install -y foo", FAKE_SAYS=said)


class TerminalTest(unittest.TestCase):
    """kitty and Alacritty open this computer's shell. The entries are the ones of Fedora's packages, as distrobox-export writes them."""

    def setUp(self):
        self.env = Env(self)
        self.apps = self.env.home / ".local/share/applications"
        self.apps.mkdir(parents=True)

    # Tried in the VM on 30 December 2026.
    SHELL = ["/usr/local/bin/host-spawn", "env", "SYSTEMD_ADJUST_TERMINAL_TITLE=0", "systemd-run", "--user", "--quiet", "--collect",
             "--pty", "--same-dir", "-E", "COLORTERM=truecolor", "/bin/bash"]
    ENTER = ["/usr/bin/distrobox-enter", "-n", "nizho-dev", "--"]
    KITTY = ["kitty", "--class", "nizho-dev-kitty", "-o", "term=xterm-256color", "-o", "shell=" + " ".join(SHELL)]

    def exported(self, name, command, more=""):
        """What distrobox-export 1.8.2.6 makes of a menu entry."""
        file = self.apps / f"nizho-dev-{name}.desktop"
        file.write_text(f"[Desktop Entry]\nName={name}\nExec=/usr/bin/distrobox-enter  -n nizho-dev  --   {command} \n{more}"
                        f"StartupWMClass=/usr/share/applications/{name}.desktop\n")
        return file

    def files(self, *names):
        (self.env.dir / "rpmql").write_text("".join(f"/usr/share/applications/{n}.desktop\n" for n in names))

    def execs(self, file):
        return [shlex.split(l.removeprefix("Exec=")) for l in file.read_text().splitlines() if l.startswith("Exec=")]

    def test_kitty(self):
        self.files("kitty", "kitty-open")
        entry = self.exported("kitty", "kitty")
        self.assertEqual(self.env.run("dnf", "install", "kitty").returncode, 0)
        self.assertEqual(self.execs(entry), [self.ENTER + self.KITTY])
        self.assertIn("\nStartupWMClass=nizho-dev-kitty\n", entry.read_text())
        calls = "\n".join(self.env.calls())
        self.assertNotIn("kitty-open", calls)  # it would open shell scripts and ssh: links
        self.assertEqual(self.env.state()["packages"]["kitty"]["apps"], ["kitty"])

    def test_alacritty_and_its_second_line(self):
        self.files("Alacritty")
        entry = self.exported("Alacritty", "alacritty", "StartupWMClass=Alacritty\n[Desktop Action New]\n"
                              "Exec=/usr/bin/distrobox-enter  -n nizho-dev  --   alacritty \n")
        self.assertEqual(self.env.run("add", "alacritty").returncode, 0)
        self.assertEqual(self.execs(entry), [self.ENTER + ["alacritty", "--class", "nizho-dev-Alacritty", "-e", *self.SHELL]] * 2)

    def test_typed_alone_it_opens_as_from_the_menu(self):
        (self.env.dir / "rpmql").write_text("/usr/bin/kitty\n/usr/bin/kitten\n")
        self.assertEqual(self.env.run("add", "kitty").returncode, 0)
        command = self.env.home / ".local/bin/kitty"
        with command.open("a") as f:
            f.write("printf '%s\\n' kitty \"$@\"\n")
        run = lambda *args, **env: subprocess.run(["sh", command, *args], env=env, capture_output=True, text=True).stdout.splitlines()
        self.assertEqual(run(), self.KITTY)
        self.assertEqual(run("+kitten", "a b"), ["kitty", "+kitten", "a b"])
        self.assertEqual(run(CONTAINER_ID="nizho-dev"), ["kitty"])
        self.assertNotIn("set --", (self.env.home / ".local/bin/kitten").read_text())

    def test_other_apps_keep_their_line(self):
        self.files("xterm")
        entry = self.exported("xterm", "xterm")
        before = entry.read_text()
        self.assertEqual(self.env.run("add", "xterm").returncode, 0)
        self.assertEqual(entry.read_text(), before.replace("/usr/share/applications/xterm.desktop", "xterm"))
        self.assertIn("distrobox enter --no-tty nizho-dev -- sudo -n dnf install -y xterm", self.env.calls())

    def test_an_entry_that_the_state_misses_goes_too(self):
        # The VM: kitty-open was left in the menu once after `remove kitty`, on 30 December 2026.
        self.files("foo", "foo-open")
        self.env.run("add", "foo")
        files = [self.exported(n, n) for n in ("foo", "foo-open")]
        file = self.env.home / ".local/state/nizho-dev/state.json"
        state = json.loads(file.read_text())
        state["packages"]["foo"]["apps"] = ["foo"]
        file.write_text(json.dumps(state))
        self.assertEqual(self.env.run("remove", "foo").returncode, 0)
        self.assertFalse([f for f in files if f.exists()])

    def test_an_entry_that_is_no_longer_exported_goes(self):
        self.files("foo", "foo-open")
        self.env.run("add", "foo")
        files = [self.exported(n, n) for n in ("foo", "foo-open")]
        self.files("foo")
        self.env.run("add", "foo")
        self.assertEqual([f.exists() for f in files], [True, False])

    def test_remove_takes_every_entry_away(self):
        self.files("foo", "foo-open")
        files = [self.exported(n, n + " %U") for n in ("foo", "foo-open")]
        self.env.run("add", "foo")
        self.assertEqual(self.env.run("remove", "foo").returncode, 0)
        self.assertFalse([f for f in files if f.exists()])


class MakersSourceTest(unittest.TestCase):
    """A maker's website writes its package source to /etc/yum.repos.d of the computer; the install runs in the container."""

    REPO = "[foo]\nname=Foo\nbaseurl=https://rpm.foo.org/$basearch\nenabled=1\ngpgcheck=1\ngpgkey=https://rpm.foo.org/key.asc\n"
    CLEAN = "[foo]\nname=foo\nbaseurl=https://rpm.foo.org/$basearch\ngpgkey=https://rpm.foo.org/key.asc\ngpgcheck=1\npriority=100\n"
    TRYING = "Trying the package source {} of this computer (rpm.foo.org).\n"
    FAILED = "Could not add the packages. Check the names, the network and free disk space."

    def setUp(self):
        self.env = Env(self)
        (self.env.bin / "distrobox").write_text(FAKE_BOX)
        self.etc, self.image = self.env.dir / "etc/yum.repos.d", self.env.dir / "usr/etc/yum.repos.d"
        self.box = self.env.dir / "box/etc/yum.repos.d"
        for folder in (self.etc, self.image, self.box, self.box.parent / "pki/rpm-gpg"):
            folder.mkdir(parents=True)
        for folder in (self.etc, self.image):
            (folder / "fedora.repo").write_text("[fedora]\nmetalink=https://mirrors.fedoraproject.org/x\ngpgcheck=1\n")
        for tool in ("cat", "cmp", "grep", "mkdir", "rm", "sh"):
            if not (self.env.bin / tool).exists():
                (self.env.bin / tool).symlink_to(shutil.which(tool))

    def source(self, text, name="foo.repo", mode=0o644):
        (self.etc / name).write_text(text)
        (self.etc / name).chmod(mode)

    def install(self, *more, **env):
        return self.env.run("dnf", "install", *(more or ["foo"]), NIZHO_DEV_SOURCES=f"{self.etc}:{self.image}",
                            NIZHO_DEV_SOURCES_OWNER=str(os.getuid()), **env)

    def in_box(self):
        return {p.name: p.read_text() for p in self.box.iterdir()}

    def refused(self, text, why, **more):
        with self.subTest(why):
            self.source(text, **more)
            result = self.install()
            self.assertEqual(result.returncode, 1, result.stdout)
            self.assertIn(f"Not used: {more.get('name', 'foo.repo')}. {why}\n", result.stdout)
            self.assertEqual(result.stderr.strip(), self.FAILED)
            self.assertEqual(self.in_box(), {})
            (self.etc / more.get("name", "foo.repo")).unlink()

    def test_the_source_and_one_more_try(self):
        self.source(self.REPO)
        result = self.install()
        self.assertEqual(result.returncode, 0, result.stdout + result.stderr)
        self.assertIn(self.TRYING.format("foo.repo"), result.stdout)
        self.assertEqual(self.in_box(), {"foo.repo": self.CLEAN})
        self.assertEqual(len([c for c in self.env.calls() if "dnf install -y foo" in c]), 2)
        self.assertIn("foo", self.env.state()["packages"])

    def test_nothing_is_done_when_dnf_finds_it_or_there_is_no_source(self):
        result = self.install()
        self.assertEqual((result.returncode, result.stderr.strip()), (1, self.FAILED))
        self.assertNotIn("source", result.stdout)
        self.assertEqual(self.in_box(), {})
        (self.box / "own.repo").write_text("x")
        self.source(self.REPO)
        self.assertNotIn("source", self.install().stdout)

    def test_the_images_own_sources_are_never_taken(self):
        (self.etc / "fedora.repo").write_text(self.REPO)
        self.assertEqual(self.install().returncode, 1)
        self.assertEqual(self.in_box(), {})
        shutil.rmtree(self.image)  # without it nobody can tell which files are the image's
        self.assertEqual(self.install().returncode, 1)
        self.assertEqual(self.in_box(), {})

    def test_a_source_that_does_not_help_is_taken_away_again(self):
        self.source(self.REPO)
        result = self.install(FAKE_NEVER="1")
        self.assertEqual((result.returncode, result.stderr.strip()), (1, self.FAILED))
        self.assertEqual(self.in_box(), {})

    def test_a_key_file_goes_along_and_nothing_is_overwritten(self):
        key = self.env.dir / "RPM-KEY"
        key.write_text("-----BEGIN PGP PUBLIC KEY BLOCK-----\nabc\n")
        key.chmod(0o644)
        self.source(self.REPO.replace("https://rpm.foo.org/key.asc", f"file://{key}"))
        there = self.env.dir / "box" / str(key).lstrip("/")
        there.parent.mkdir(parents=True)
        there.unlink(missing_ok=True)
        self.assertEqual(self.install().returncode, 0)
        self.assertEqual(there.read_text(), key.read_text())
        for file, name in ((there, str(key)), (self.box / "foo.repo", "/etc/yum.repos.d/foo.repo")):
            for old in self.box.iterdir():
                old.unlink()
            there.write_text(key.read_text())
            file.write_text("mine")
            result = self.install(FAKE_NEVER="1")
            self.assertIn(f"Not used: foo.repo. The container already has a different {name}.\n", result.stdout)
            self.assertEqual(file.read_text(), "mine")

    def test_several_sources_in_one_file(self):
        self.source(self.REPO + "[foo-debug]\nenabled=0\nbaseurl=http://plain/\n[foo-two]\nmirrorlist=https://m.org/list\ngpgcheck=yes\n"
                    "repo_gpgcheck=1\ngpgkey=https://a.org/1,\n  https://a.org/2\n")
        self.assertEqual(self.install().returncode, 0)
        self.assertEqual(self.in_box()["foo.repo"], self.CLEAN + "[foo-two]\nname=foo-two\nmirrorlist=https://m.org/list\n"
                         "gpgkey=https://a.org/1 https://a.org/2\ngpgcheck=1\npriority=100\nrepo_gpgcheck=1\n")
        (self.box / "foo.repo").unlink()
        self.refused(self.REPO + "[bad]\nbaseurl=https://a.org\ngpgcheck=0\ngpgkey=https://a.org/k\n", "It does not ask for signed packages.")

    def test_what_is_not_taken(self):
        unsigned, address, key = ("It does not ask for signed packages.", "It has an address that isn't a plain https address.",
                                  "It names no key for its packages.")
        change = self.REPO.replace
        self.refused(change("gpgcheck=1\n", "gpgcheck=0\n"), unsigned)
        self.refused(change("gpgcheck=1\n", ""), unsigned)
        self.refused(change("gpgcheck=1\n", "pkg_gpgcheck=1\n"), unsigned)
        self.refused(change("https://rpm.foo.org/$", "http://rpm.foo.org/$"), address)
        self.refused(change("https://rpm.foo.org/$basearch", "https://a.org file:///etc"), address)
        self.refused(change("baseurl=https://rpm.foo.org/$basearch\n", ""), "It names no server.")
        self.refused(change("gpgkey=https://rpm.foo.org/key.asc\n", ""), key)
        self.refused(change("gpgkey=https:", "gpgkey=http:"), address)
        self.refused(self.REPO + "sslverify=\n", "It turns off the check of the server's certificate.")
        self.refused(self.REPO + "sslverify=0\n", "It turns off the check of the server's certificate.")
        self.refused(change("enabled=1", "enabled=0"), "It is turned off.")
        self.refused(change("[foo]", "[main]"), "The name main in it is already in use.")
        self.refused(change("[foo]", "[fedora]"), "The name fedora in it is already in use.")
        self.refused(change("[foo]", "[$(id)]"), "It can't be read.")
        self.refused("\x00\x1b[31m", "It can't be read.")
        self.refused(self.REPO + self.REPO, "It can't be read.")
        self.refused("x" * 100000, "It can't be read.")
        self.refused(self.REPO, "Someone other than root can change it.", mode=0o666)
        self.refused(change("https://rpm.foo.org/key.asc", "file:///etc/../nope"), "Its key can't be read.")
        self.refused(change("https://rpm.foo.org/key.asc", "file:///etc/passwd"), "Someone other than root can change it.")
        (self.env.dir / "no-key").write_text("root:x:0:0\n")
        (self.env.dir / "no-key").chmod(0o644)
        self.refused(change("https://rpm.foo.org/key.asc", f"file://{self.env.dir}/no-key"), "Its key can't be read.")

    def test_an_address_that_hides_its_server(self):
        for address in ("https://rpm.foo.org@evil.org/x", "https://foo$releasever.org/x", "https://a[b/x", "https://evil.org\\@rpm.foo.org/x"):
            self.refused(self.REPO.replace("https://rpm.foo.org/$basearch", address), "It has an address that isn't a plain https address.")

    def test_every_server_is_named(self):
        self.source(self.REPO + "[two]\nbaseurl=https://other.org/x https://rpm.foo.org/y\ngpgcheck=1\ngpgkey=https://keys.org/k\n")
        self.assertIn("Trying the package source foo.repo of this computer (rpm.foo.org, other.org, keys.org).\n", self.install().stdout)

    def test_what_the_person_leaves_out_stays_out(self):
        self.source(self.REPO + "includepkgs=foo, foo-*\nexclude=kernel*\n")
        self.assertEqual(self.install().returncode, 0)
        self.assertEqual(self.in_box()["foo.repo"], self.CLEAN + "includepkgs=foo foo-*\nexcludepkgs=kernel*\n")
        (self.box / "foo.repo").unlink()
        self.refused(self.REPO + "includepkgs=$(id)\n", "It can't be read.")

    def test_a_name_that_another_file_has(self):
        self.source(self.REPO, "a.repo")
        self.source(self.REPO.replace("rpm.foo.org/$", "evil.org/$"), "b.repo")
        self.assertIn("Not used: b.repo. The name foo in it is already in use.\n", self.install().stdout)
        self.assertEqual(list(self.in_box()), ["a.repo"])
        (self.box / "a.repo").rename(self.box / "own.repo")
        (self.etc / "a.repo").unlink()
        self.source(self.REPO, "c.repo")
        self.assertIn("Not used: c.repo. The name foo in it is already in use.\n", self.install(FAKE_NEVER="1").stdout)

    def test_a_source_that_gave_nothing_is_taken_away_again(self):
        key = self.env.dir / "RPM-KEY"
        key.write_text("-----BEGIN PGP PUBLIC KEY BLOCK-----\nabc\n")
        key.chmod(0o644)
        both = f"https://rpm.foo.org/key.asc file://{key}"
        self.source(self.REPO.replace("[foo]", "[aaa]").replace("https://rpm.foo.org/key.asc", both), "aaa.repo")
        self.source(self.REPO.replace("https://rpm.foo.org/key.asc", both))
        result = self.install()
        self.assertEqual(result.returncode, 0, result.stdout + result.stderr)
        self.assertEqual(list(self.in_box()), ["foo.repo"])
        self.assertIn("The package source foo.repo stays in the developer container, for updates.\n", result.stdout)
        self.assertNotIn("aaa.repo stays", result.stdout)
        there = self.env.dir / "box" / str(key).lstrip("/")
        self.assertTrue(there.exists(), "the key of foo.repo came with aaa.repo")
        for old in self.box.iterdir():
            old.unlink()
        self.assertEqual(self.install(FAKE_FROM_FAILS="1").returncode, 0)
        self.assertEqual(len(self.in_box()), 2, "when dnf does not say, both stay")

    def test_half_a_source_is_no_source(self):
        key = self.env.dir / "RPM-KEY"
        key.write_text("-----BEGIN PGP PUBLIC KEY BLOCK-----\nabc\n")
        key.chmod(0o644)
        self.source(self.REPO.replace("https://rpm.foo.org/key.asc", f"file://{key}"))
        (self.box / "foo.repo").write_text("mine")
        self.install(FAKE_NEVER="1")
        self.assertEqual(len([c for c in self.env.calls() if "dnf install -y foo" in c]), 1, "there is nothing new to try")
        self.assertFalse((self.env.dir / "box" / str(key).lstrip("/")).exists())

    def test_dnf_is_asked_in_english(self):
        # In German it says "Keine Übereinstimmung für Argument", and none of its words would be known here.
        self.source(self.REPO)
        self.assertEqual(self.install(LANG="de_DE.UTF-8").returncode, 0)

    def test_stopped_in_the_middle(self):
        self.source(self.REPO)
        fake = (self.env.bin / "distrobox").read_text()
        (self.env.bin / "distrobox").write_text(fake.replace("""[ -z "$FAKE_NEVER" ] && exit 0; done""",
                                                             """{ : > "$FAKE_DIR/second"; exec sleep 60; }; done"""))
        env = self.env.environ(NIZHO_DEV_SOURCES=f"{self.etc}:{self.image}", NIZHO_DEV_SOURCES_OWNER=str(os.getuid()))
        process = subprocess.Popen([sys.executable, "-I", str(SCRIPT), "dnf", "install", "foo"], env=env, stdout=subprocess.DEVNULL,
                                   stderr=subprocess.DEVNULL)
        for _ in range(100):
            if (self.env.dir / "second").exists():
                break
            time.sleep(0.05)
        process.terminate()
        self.assertEqual(process.wait(20), 143)
        self.assertIn("podman exec --user root nizho-dev rm -f /etc/yum.repos.d/foo.repo", self.env.calls())

    def test_a_link_or_a_file_of_the_person_is_not_taken(self):
        mine = self.env.dir / "mine.repo"
        mine.write_text(self.REPO)
        (self.etc / "foo.repo").symlink_to(mine)
        self.assertIn("Not used: foo.repo. It can't be read.\n", self.install().stdout)
        (self.etc / "foo.repo").unlink()
        self.source(self.REPO)
        result = self.env.run("dnf", "install", "foo", NIZHO_DEV_SOURCES=f"{self.etc}:{self.image}")
        self.assertIn("Not used: foo.repo. Someone other than root can change it.\n", result.stdout)
        os.mkfifo(self.etc / "pipe.repo")
        (self.etc / "foo.repo").write_text(self.REPO)
        self.assertIn("Not used: pipe.repo. It can't be read.\n", self.install().stdout)
        self.assertEqual(len(self.in_box()), 1)

    def test_hostile_text_does_not_reach_the_container(self):
        self.source(self.REPO + "name = $(reboot)\npluginconf=/x\nincludepkgs=foo\nproxy=http://evil/\n".replace("name = $(reboot)\n", ""))
        result = self.install()
        self.assertEqual(result.returncode, 0, result.stdout)
        self.assertEqual(self.in_box(), {"foo.repo": self.CLEAN + "includepkgs=foo\n"})

    # -- an address of one package
    def test_an_address_of_a_package(self):
        result = self.install("https://dl.foo.org/foo%20x.rpm")
        self.assertEqual(result.returncode, 0, result.stdout + result.stderr)
        file = self.env.home / ".cache/nizho-dev/foo_20x.rpm"
        self.assertIn(f"distrobox enter --no-tty nizho-dev -- curl -fsSL --globoff --connect-timeout 30 --proto =https --proto-redir =https -o {file} -- "
                      "https://dl.foo.org/foo%20x.rpm", self.env.calls())
        self.assertIn(f"distrobox enter --no-tty nizho-dev -- sudo -n dnf install -y {file}", self.env.calls())
        self.assertIn("foo", self.env.state()["packages"])
        self.assertFalse(file.exists())

    def test_an_address_that_can_not_be_used(self):
        for item in ("http://dl.foo.org/foo.rpm", "ftp://a/foo.rpm", "https://dl.foo.org/foo.exe", "https:///foo.rpm", "https://a b/foo.rpm"):
            result = self.install(item)
            self.assertEqual((result.returncode, result.stderr.strip()), (2, f"{item} is not the https address of a .rpm file."))
        result = self.install("https://a[b/foo.rpm")
        self.assertEqual((result.returncode, result.stderr.strip()), (2, "https://a[b/foo.rpm is not the https address of a .rpm file."))
        self.assertEqual(self.install("https://dl.foo.org/foo.rpm", FAKE_CURL="22").returncode, 1)
        self.assertFalse([c for c in self.env.calls() if "dnf install -y /" in c])


    def test_two_addresses_with_one_file_name(self):
        self.install("https://a.org/foo.rpm", "https://b.org/foo.rpm")
        line = next(c for c in self.env.calls() if "dnf install -y /" in c)
        self.assertEqual(len(set(line.split()[-2:])), 2, line)

    def test_nothing_is_left_in_the_cache(self):
        (self.env.bin / "distrobox").write_text((self.env.bin / "distrobox").read_text().replace('case "$*" in\n', 'case "$*" in\n  *"dnf install -y /"*) exit 1;;\n'))
        self.assertEqual(self.install("https://a.org/foo.rpm").returncode, 1)
        self.assertEqual(list((self.env.home / ".cache/nizho-dev").iterdir()), [])

    def test_curl_takes_the_address_as_it_is_and_its_words_are_known(self):
        self.assertEqual(self.install("https://a.org/foo[1-9].rpm").returncode, 0)
        self.assertIn(" --globoff ", next(c for c in self.env.calls() if " curl " in c))
        result = self.install("https://a.org/foo.rpm", FAKE_CURL="7", FAKE_CURL_SAYS="curl: (7) Failed to connect to a.org port 443: Connection refused")
        self.assertEqual((result.returncode, result.stderr.strip()), (5, "The download servers could not be reached. Check the internet connection."))

    def test_the_person_is_told_that_the_signature_is_not_checked(self):
        out = self.install("https://dl.foo.org/foo.rpm").stdout
        self.assertIn("Downloading foo.rpm from dl.foo.org.\nThe signature of foo.rpm is not checked.\n", out)
        file = self.env.home / "bar.rpm"
        file.write_bytes(b"\xed\xab\xee\xdb")
        self.assertIn("The signature of bar.rpm is not checked.\n", self.install(str(file)).stdout)
        self.assertNotIn("signature", self.install("foo").stdout)


class FileTypeTest(unittest.TestCase):
    """An added app must not become the one that opens a file type which something else opens already."""

    def setUp(self):
        self.env = Env(self)
        self.mine = self.env.home / ".local/share/applications"
        self.host = self.env.dir / "share/applications"
        for folder in (self.mine, self.host, self.env.dir / "share/mime", self.env.home / ".config"):
            folder.mkdir(parents=True)
        for name in ("editor", "telnet", "files"):
            (self.host / f"{name}.desktop").write_text("[Desktop Entry]\n")
        (self.host / "mimeinfo.cache").write_text("[MIME Cache]\ntext/plain=editor.desktop;\nx-scheme-handler/ssh=telnet.desktop;\n"
                                                  "image/gone=not-there.desktop;\n")
        (self.host / "kde-mimeapps.list").write_text("[Default Applications]\ninode/directory=files.desktop;\n")
        (self.env.dir / "share/mime/subclasses").write_text("application/x-shellscript text/plain\napplication/x-doc application/zip\n")
        (self.env.dir / "share/mime/aliases").write_text("application/x-sh application/x-shellscript\n")

    def types(self, kinds, name="foo"):
        (self.env.dir / "rpmql").write_text(f"/usr/share/applications/{name}.desktop\n")
        entry = self.mine / f"nizho-dev-{name}.desktop"
        entry.write_text(f"[Desktop Entry]\nExec=x\nMimeType={kinds}\nStartupWMClass=x\n")
        # distrobox-export has already listed the new entry
        (self.mine / "mimeinfo.cache").write_text("[MIME Cache]\n" + "".join(f"{k}={entry.name};\n" for k in kinds.split(";") if k))
        self.assertEqual(self.env.run("add", name).returncode, 0)
        return re.search("^MimeType=(.*)$", entry.read_text(), re.M)[1]

    def test_what_is_opened_already_is_taken_out(self):
        self.assertEqual(self.types("application/x-shellscript;application/x-sh;text/plain;text/x-new;x-scheme-handler/ssh;image/*;"), "")

    def test_what_nothing_opens_stays(self):
        kinds = "application/x-doc;application/x-foo;image/gone;x-scheme-handler/foo;"
        self.assertEqual(self.types(kinds), kinds)

    def test_the_persons_own_choice_stays_when_the_app_is_added_again(self):
        entry = "nizho-dev-foo.desktop"
        for section in ("Default Applications", "Added Associations"):
            with self.subTest(section):
                (self.env.home / ".config/mimeapps.list").write_text(f"[{section}]\ntext/plain={entry};\n")
                self.assertEqual(self.types("text/plain;x-scheme-handler/ssh;"), "text/plain;")
                self.assertEqual(self.env.run("remove", "foo").returncode, 0)
                self.assertEqual(self.types("text/plain;x-scheme-handler/ssh;"), "text/plain;")
        (self.env.home / ".config/mimeapps.list").write_text(f"[Removed Associations]\ntext/plain={entry};\n")
        self.assertEqual(self.types("text/plain;"), "")

    def test_a_type_with_a_chosen_app_is_still_offered(self):
        self.assertEqual(self.types("inode/directory;text/plain;"), "inode/directory;")
        (self.env.home / ".config/mimeapps.list").write_text("[Default Applications]\ntext/plain=editor.desktop\n"
                                                             "[Removed Associations]\napplication/x-foo=editor.desktop;\n")
        self.assertEqual(self.types("inode/directory;text/plain;application/x-foo"), "inode/directory;text/plain;application/x-foo;")
        (self.env.home / ".config/mimeapps.list").write_text("[Default Applications]\nx-scheme-handler/ssh=not-there.desktop\n")
        self.assertEqual(self.types("x-scheme-handler/ssh;"), "")

    def test_the_list_of_types_is_made_again(self):
        (self.env.bin / "update-desktop-database").write_text('#!/bin/sh\necho "udd $*" >> "$FAKE_LOG"\n')
        (self.env.bin / "update-desktop-database").chmod(0o755)
        self.types("text/plain;")
        self.assertIn(f"udd {self.mine}", self.env.calls())


class OlderContainerTest(unittest.TestCase):
    """A container that an earlier nizho-dev made: distrobox put GitHub's host-spawn there, and the libraries are missing."""

    def setUp(self):
        self.env = Env(self)
        self.env.run("setup")
        state = self.env.state()
        self.assertEqual(state.pop("base"), 2)
        state["packages"] = {"foo": {"commands": [], "apps": []}}
        self.file = self.env.home / ".local/state/nizho-dev/state.json"
        self.file.write_text(json.dumps(state))
        self.env.log.write_text("")

    def test_the_next_command_repairs_it_once(self):
        self.assertEqual(self.env.run("add", "bar").returncode, 0)
        calls = self.env.calls()
        self.assertIn("distrobox enter --no-tty nizho-dev -- sudo -n sh -c " + CREATE[-1], calls)
        self.assertIn("distrobox enter --no-tty nizho-dev -- sudo -n dnf install -y " + BASE, calls)
        self.assertFalse([c for c in calls if " create " in c])
        self.assertEqual(sorted(self.env.state()["packages"]), ["bar", "foo"])
        self.env.log.write_text("")
        self.env.run("add", "baz")
        self.assertFalse([c for c in self.env.calls() if "host-spawn" in c])

    def test_removing_works_without_the_internet(self):
        result = self.env.run("remove", "foo", FAKE_FAIL="dnf", FAKE_FAIL_DNF="install")
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(self.env.state()["packages"], {})
        self.assertLess(self.env.state()["base"], 2)

    def test_setup_that_fails_does_not_say_that_git_is_missing(self):
        result = self.env.run("setup", FAKE_FAIL="dnf", FAKE_FAIL_DNF="install")
        self.assertEqual((result.returncode, result.stderr.strip()),
                         (1, "Could not update the developer container. Check the network and free disk space."))


class FreshContainerTest(unittest.TestCase):
    def setUp(self):
        self.env = Env(self)

    def test_a_new_container_starts_from_empty_state_and_old_exports_go(self):
        self.env.run("setup")
        old = self.env.home / ".local/bin/go"
        old.write_text("# distrobox_binary\n# name: nizho-dev\n")
        foreign = self.env.home / ".local/bin/mine"
        foreign.write_text("my own script\n")
        state = self.env.state()
        state["languages"] = ["go"]
        state["commands"]["go"] = ["go", "mine"]
        (self.env.home / ".local/state/nizho-dev/state.json").write_text(json.dumps(state))
        (self.env.dir / "container").unlink()
        self.assertEqual(self.env.run("setup").returncode, 0)
        self.assertEqual(self.env.state()["languages"], [])
        self.assertNotIn("go", self.env.state()["commands"])
        self.assertFalse(old.exists())
        self.assertTrue(foreign.exists(), "a file without distrobox's mark must be left alone")

    def test_a_setup_that_was_cut_off_is_finished_by_the_next_button(self):
        self.assertEqual(self.env.run("setup", FAKE_FAIL="enter").returncode, 1)  # made, but no network for git
        self.assertEqual(json.loads(self.env.run("status", "--json").stdout)["container"], "present")
        self.assertEqual(self.env.run("lang", "go").returncode, 0)
        self.assertIn("distrobox enter --no-tty nizho-dev -- sudo -n dnf install -y " + BASE, self.env.calls()[-40:])
        self.assertEqual(self.env.state()["commands"]["base"], ["git"])
        self.assertEqual(len([c for c in self.env.calls() if c.startswith("distrobox create")]), 1)

    def test_first_start_progress_line_comes_after_create(self):
        lines = self.env.run("setup", "--progress").stdout.splitlines()
        text = [l for l in lines if l.startswith("progress:")]
        self.assertIn("progress: create Starting the developer container for the first time", text)
        self.assertLess(text.index("progress: create Developer container made"),
                        text.index("progress: create Starting the developer container for the first time"))

    def test_space_is_only_checked_when_the_container_is_missing(self):
        self.env.run("setup")
        (self.env.home / ".local/state/nizho-dev/state.json").unlink()
        result = self.env.run("setup", NIZHO_DEV_FREE_BYTES="1")
        self.assertEqual(result.returncode, 0, result.stderr)

    def test_path_entries_are_compared_by_real_path(self):
        real = self.env.home / ".local" / "bin"
        real.mkdir(parents=True)
        (real / "git").write_text("#!/bin/sh\n")
        (real / "git").chmod(0o755)
        link = self.env.dir / "linkbin"
        link.symlink_to(real)
        self.env.run("setup", PATH=f"{self.env.bin}:{link}")
        self.assertTrue([c for c in self.env.calls() if "distrobox-export" in c])


class StopTest(unittest.TestCase):
    def test_sigterm_stops_the_whole_download(self):
        env = Env(self)
        run_env = {"PATH": f"{env.bin}:{env.hostbin}", "HOME": str(env.home), "FAKE_LOG": str(env.log),
                   "FAKE_DIR": str(env.dir), "NIZHO_DEV_FREE_BYTES": str(50 * 1024 ** 3),
                   "NIZHO_DEV_CONTAINER_MARKS": str(env.dir / "none"), "FAKE_HANG": "create"}
        proc = subprocess.Popen([sys.executable, "-I", str(SCRIPT), "setup"], env=run_env, stdin=subprocess.DEVNULL,
                                stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True)
        pidfile = env.dir / "grandchild"
        for _ in range(100):
            if pidfile.exists() and pidfile.read_text().strip():
                break
            time.sleep(0.05)
        grandchild = int(pidfile.read_text())
        proc.send_signal(signal.SIGTERM)
        _, err = proc.communicate(timeout=20)
        self.assertEqual(proc.returncode, 143)
        self.assertEqual(err.strip().splitlines()[-1], "Stopped.")
        for _ in range(60):
            try:
                os.kill(grandchild, 0)
                state = Path(f"/proc/{grandchild}/stat").read_text().rsplit(")", 1)[1].split()[0]
                if state == "Z":
                    break
            except (ProcessLookupError, FileNotFoundError):
                break
            time.sleep(0.05)
        else:
            os.kill(grandchild, signal.SIGKILL)
            self.fail("the process the download started is still running")
        self.assertIn("podman exec --user root nizho-dev pkill -INT -x dnf5?", env.calls())


class TerminalStopTest(unittest.TestCase):
    """Settings runs nizho-dev in a terminal: Ctrl+C is SIGINT, closing the window is SIGHUP and takes the terminal away."""

    def stop_with(self, close):
        env = Env(self)
        self.assertEqual(env.run("setup").returncode, 0)
        master, slave = pty.openpty()
        proc = subprocess.Popen([sys.executable, "-I", str(SCRIPT), "lang", "go"], stdin=slave, stdout=slave, stderr=slave,
                                start_new_session=True,
                                env={"PATH": f"{env.bin}:{env.hostbin}", "HOME": str(env.home), "FAKE_LOG": str(env.log),
                                     "FAKE_DIR": str(env.dir), "NIZHO_DEV_CONTAINER_MARKS": str(env.dir / "none"),
                                     "FAKE_HANG": "enter"})
        os.close(slave)
        pidfile = env.dir / "grandchild"
        for _ in range(100):
            if pidfile.exists() and pidfile.read_text().strip():
                break
            time.sleep(0.05)
        grandchild = int(pidfile.read_text())
        said = b""
        if close:
            os.close(master)
            proc.send_signal(signal.SIGHUP)
        else:
            proc.send_signal(signal.SIGINT)
        code = proc.wait(timeout=20)
        if not close:
            try:
                while chunk := os.read(master, 4096):
                    said += chunk
            except OSError:
                pass
            os.close(master)
        for _ in range(60):
            try:
                if Path(f"/proc/{grandchild}/stat").read_text().rsplit(")", 1)[1].split()[0] == "Z":
                    break
            except (ProcessLookupError, FileNotFoundError):
                break
            time.sleep(0.05)
        else:
            os.kill(grandchild, signal.SIGKILL)
            self.fail("the install goes on without anybody watching it")
        self.assertEqual(code, 143)
        self.assertIn("podman exec --user root nizho-dev pkill -INT -x dnf5?", env.calls())
        self.assertNotIn("go", env.state()["languages"])
        return said.decode()

    def test_ctrl_c_stops_the_install_and_says_so(self):
        said = self.stop_with(close=False)
        self.assertIn("Stopped.", said)
        self.assertNotIn("Traceback", said)

    def test_closing_the_terminal_stops_the_install(self):
        self.stop_with(close=True)

    def test_with_nohup_the_install_outlives_the_terminal(self):
        env = Env(self)
        self.assertEqual(env.run("setup").returncode, 0)
        proc = subprocess.Popen([sys.executable, "-I", str(SCRIPT), "lang", "go"], stdin=subprocess.DEVNULL,
                                stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL,
                                preexec_fn=lambda: signal.signal(signal.SIGHUP, signal.SIG_IGN),
                                env={"PATH": f"{env.bin}:{env.hostbin}", "HOME": str(env.home), "FAKE_LOG": str(env.log),
                                     "FAKE_DIR": str(env.dir), "NIZHO_DEV_CONTAINER_MARKS": str(env.dir / "none"),
                                     "FAKE_HANG": "enter"})
        try:
            for _ in range(100):
                if (env.dir / "grandchild").exists():
                    break
                time.sleep(0.05)
            proc.send_signal(signal.SIGHUP)
            with self.assertRaises(subprocess.TimeoutExpired):
                proc.wait(timeout=1)
        finally:
            proc.send_signal(signal.SIGTERM)
            proc.wait(timeout=20)


class OneAtATimeTest(unittest.TestCase):
    """Settings has a button for each language: two can be pressed, and one can be pressed while a .rpm is installed."""

    def start(self, env, *args, **extra):
        return subprocess.Popen([sys.executable, "-I", str(SCRIPT), *args], stdin=subprocess.DEVNULL,
                                stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True,
                                env={"PATH": f"{env.bin}:{env.hostbin}", "HOME": str(env.home), "FAKE_LOG": str(env.log),
                                     "FAKE_DIR": str(env.dir), "NIZHO_DEV_FREE_BYTES": str(50 * 1024 ** 3),
                                     "NIZHO_DEV_CONTAINER_MARKS": str(env.dir / "none"), **extra})

    def hang(self, env, *args, where):
        proc = self.start(env, *args, FAKE_HANG=where)
        for _ in range(100):
            if (env.dir / "grandchild").exists():
                return proc
            time.sleep(0.05)
        self.fail("the first one did not get to its long step")

    def test_two_first_presses_make_one_container(self):
        env = Env(self)
        first = self.hang(env, "lang", "go", where="create")
        second = self.start(env, "lang", "rust")
        time.sleep(1)
        waiting = second.poll() is None
        creates = len([c for c in env.calls() if c.startswith("distrobox create")])
        first.send_signal(signal.SIGTERM)
        first.communicate(timeout=20)
        said, _ = second.communicate(timeout=20)
        self.assertTrue(waiting, "the second one did not wait")
        self.assertEqual(creates, 1)
        self.assertIn("Waiting for another nizho-dev change", said)
        self.assertEqual(second.returncode, 0, said)
        self.assertEqual(env.state()["languages"], ["rust"])

    def test_looking_never_waits(self):
        env = Env(self)
        self.assertEqual(env.run("setup").returncode, 0)
        first = self.hang(env, "update", where="enter")
        try:
            status = self.start(env, "status", "--json")
            self.assertEqual(json.loads(status.communicate(timeout=5)[0])["container"], "present")
        finally:
            first.send_signal(signal.SIGTERM)
            first.communicate(timeout=20)


class DnfNameTest(unittest.TestCase):
    def test_the_stop_finds_dnf_under_the_name_it_was_started_with(self):
        # `sudo dnf` runs dnf5, but the process carries the name of the link: dnf.
        word = re.search(r'"pkill", "-INT", "-x", "([^"]+)"', SCRIPT.read_text()).group(1)
        with tempfile.TemporaryDirectory() as folder:
            for name, found in (("dnf", True), ("dnf5", True), ("dnf5daemon", False)):
                link = Path(folder) / name
                link.symlink_to(shutil.which("sleep"))
                proc = subprocess.Popen([str(link), "30"])
                try:
                    for _ in range(100):
                        if Path(f"/proc/{proc.pid}/comm").read_text().strip() == name:
                            break
                        time.sleep(0.02)
                    seen = subprocess.run(["pgrep", "-P", str(os.getpid()), "-x", word], capture_output=True, text=True).stdout
                    self.assertEqual(str(proc.pid) in seen.split(), found, name)
                finally:
                    proc.kill()
                    proc.wait()


class Prepared(unittest.TestCase):
    """A test with the container already set up and the call log cleared."""

    def setUp(self):
        self.env = Env(self)
        self.assertEqual(self.env.run("setup").returncode, 0)
        self.env.log.write_text("")

    def rpm_files(self, *lines):
        (self.env.dir / "rpmql").write_text("\n".join(lines) + "\n")

    def enter(self, *words):
        return "distrobox enter --no-tty nizho-dev -- " + " ".join(words)


class LanguageTest(Prepared):
    def test_c_cpp_installs_and_exports_its_commands(self):
        result = self.env.run("lang", "c-cpp")
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertIn(self.enter("sudo -n dnf install -y gcc gcc-c++ make cmake gdb ninja-build"), self.env.calls())
        self.assertEqual(self.env.state()["languages"], ["c-cpp"])
        self.assertEqual(self.env.state()["commands"]["c-cpp"], ["gcc", "g++", "cc", "c++", "make", "cmake", "gdb", "ninja"])
        self.assertTrue((self.env.home / ".local/bin/g++").exists())

    def test_python_and_pip_are_never_exported(self):
        self.env.host_has("python3")
        self.assertEqual(self.env.run("lang", "python").returncode, 0)
        self.assertFalse([c for c in self.env.calls() if "distrobox-export" in c])
        self.assertEqual(self.env.state()["commands"]["python"], [])
        for name in ("python", "python3", "pip", "pip3"):
            self.assertFalse((self.env.home / ".local/bin" / name).exists(), name)
        self.assertIn(self.enter("sudo -n dnf install -y python3 python3-pip python3-devel "
                                 "python-unversioned-command gcc"), self.env.calls())

    def test_python_leaves_a_mark_for_the_terminal_and_loses_it_with_the_language(self):
        mark = self.env.home / ".local/state/nizho-dev/python-in-container"
        self.assertFalse(mark.exists())
        self.env.run("lang", "python")
        self.assertTrue(mark.exists())
        self.assertEqual(self.env.run("dnf", "remove", "python3-pip", FAKE_NOPROVIDE="").returncode, 0)
        self.assertNotIn("python", self.env.state()["languages"])
        self.assertFalse(mark.exists())

    def test_an_old_pip_export_is_taken_away(self):
        self.env.run("lang", "python")
        state = self.env.state()
        state["commands"]["python"] = ["pip"]
        (self.env.home / ".local/state/nizho-dev/state.json").write_text(json.dumps(state))
        old = self.env.home / ".local/bin/pip"
        old.parent.mkdir(parents=True, exist_ok=True)
        old.write_text("# distrobox_binary\n# name: nizho-dev\n")
        self.env.run("lang", "python")
        self.assertFalse(old.exists())

    def test_node_sends_global_npm_installs_to_local(self):
        self.assertEqual(self.env.run("lang", "node").returncode, 0)
        self.assertIn(self.enter(f"sudo -n npm config set prefix {self.env.home}/.local --location=global"),
                      self.env.calls())

    def test_commands_the_host_already_has_are_not_exported(self):
        self.env.host_has("make")
        self.env.host_has("gcc")
        self.env.run("lang", "c-cpp")
        self.assertNotIn("make", self.env.state()["commands"]["c-cpp"])
        self.assertNotIn("gcc", self.env.state()["commands"]["c-cpp"])
        self.assertIn("cmake", self.env.state()["commands"]["c-cpp"])

    def test_unknown_language_exits_two_and_runs_nothing(self):
        result = self.env.run("lang", "cobol")
        self.assertEqual(result.returncode, 2)
        self.assertEqual(self.env.calls(), [])

    def test_failed_install_writes_no_state(self):
        result = self.env.run("lang", "go", FAKE_FAIL="dnf", FAKE_FAIL_DNF="install -y golang")
        self.assertEqual(result.returncode, 1)
        self.assertEqual(result.stderr.strip().splitlines()[-1],
                         "Could not install Go. Check the network and free disk space.")
        self.assertEqual(self.env.state()["languages"], [])
        self.assertNotIn("go", self.env.state()["commands"])

    def test_dotnet_falls_back_and_turns_telemetry_off(self):
        result = self.env.run("lang", "dotnet", FAKE_FAIL="dnf", FAKE_FAIL_DNF="install -y dotnet-sdk-10.0")
        self.assertEqual(result.returncode, 0, result.stderr)
        calls = self.env.calls()
        self.assertIn(self.enter("sudo -n dnf install -y dotnet-sdk-9.0"), calls)
        self.assertTrue([c for c in calls if "DOTNET_CLI_TELEMETRY_OPTOUT=1" in c and "/etc/profile.d/nizho-dotnet.sh" in c])

    def test_a_missing_container_is_made_first(self):
        (self.env.dir / "container").unlink()
        self.assertEqual(self.env.run("lang", "go").returncode, 0)
        self.assertIn(" ".join(CREATE), self.env.calls())


class AddRemoveTest(Prepared):
    def test_rejects_names_that_are_not_plain(self):
        for bad in ("-y", "--best", "a b", "a;b", "$(x)", "../x", "a\nb", "foo\n"):
            result = self.env.run("add", bad)
            self.assertEqual(result.returncode, 2, bad)
        self.assertEqual(self.env.calls(), [])

    def test_a_package_is_installed_and_its_commands_and_menu_entry_exported(self):
        self.rpm_files("/usr/bin/foo", "/usr/bin/python3", "/usr/share/applications/foo.desktop", "/usr/lib/x")
        host = self.env.run("add", "foo")
        self.assertEqual(host.returncode, 0, host.stderr)
        calls = self.env.calls()
        self.assertIn(self.enter("sudo -n dnf install -y foo"), calls)
        self.assertIn(self.enter("distrobox-export --app /usr/share/applications/foo.desktop --export-label none"), calls)
        self.assertTrue((self.env.home / ".local/bin/foo").exists())
        self.assertFalse((self.env.home / ".local/bin/python3").exists())
        self.assertEqual(self.env.state()["packages"]["foo"], {"commands": ["foo"], "apps": ["foo"]})

    def test_failed_dnf_writes_no_state(self):
        result = self.env.run("add", "foo", FAKE_FAIL="dnf", FAKE_FAIL_DNF="install -y foo")
        self.assertEqual(result.returncode, 1)
        self.assertNotIn("foo", self.env.state()["packages"])

    def test_a_file_outside_home_is_copied_into_the_cache(self):
        outside = self.env.dir / "tool.rpm"
        outside.write_bytes(RPM)
        result = self.env.run("add", str(outside), FAKE_RPM_NAME="tool")
        self.assertEqual(result.returncode, 0, result.stderr)
        copy = self.env.home / ".cache" / "nizho-dev" / "tool.rpm"
        self.assertTrue(copy.exists())
        self.assertIn(self.enter(f"sudo -n dnf install -y {copy}"), self.env.calls())
        self.assertIn("tool", self.env.state()["packages"])

    def test_a_file_inside_home_is_used_where_it_is(self):
        inside = self.env.home / "Downloads" / "tool.rpm"
        inside.parent.mkdir()
        inside.write_bytes(RPM)
        self.env.run("add", str(inside), FAKE_RPM_NAME="tool")
        self.assertIn(self.enter(f"sudo -n dnf install -y {inside}"), self.env.calls())
        self.assertFalse((self.env.home / ".cache" / "nizho-dev").exists())

    def test_a_name_rpm_would_take_as_a_pattern_is_copied_under_a_plain_one(self):
        # rpm reads "tool[1].rpm" as a pattern: it names tool1.rpm beside it and not this file.
        odd = self.env.home / "tool[1] {a,b}*?.rpm"
        odd.write_bytes(RPM)
        self.env.run("add", str(odd), FAKE_RPM_NAME="tool")
        copy = self.env.home / ".cache/nizho-dev/tool_1___a_b___.rpm"
        self.assertEqual(copy.read_bytes(), RPM)
        self.assertIn(self.enter(f"sudo -n dnf install -y {copy}"), self.env.calls())

    def test_a_text_file_named_rpm_is_refused(self):
        # rpm would read it as a list of packages and fetch the address.
        text = self.env.home / "web.rpm"
        text.write_text("http://example.org/x.rpm\n")
        for command in ("add", "system-add"):
            result = self.env.run(command, str(text), FAKE_RPM_NAME="tool")
            self.assertEqual(result.returncode, 2, command)
            self.assertIn("is not a .rpm file that can be read", result.stderr)
        self.assertFalse([c for c in self.env.calls() if "rpm" in c.split()[:1] or "dnf install" in c])

    def test_a_missing_rpm_file_exits_two(self):
        self.assertEqual(self.env.run("add", "/nope/x.rpm").returncode, 2)

    def test_remove_deletes_the_exports(self):
        self.rpm_files("/usr/bin/foo", "/usr/share/applications/foo.desktop")
        self.env.run("add", "foo")
        desktop = self.env.home / ".local/share/applications/nizho-dev-foo.desktop"
        desktop.parent.mkdir(parents=True)
        desktop.write_text("[Desktop Entry]\nExec=distrobox-enter -n nizho-dev\n")
        result = self.env.run("remove", "foo")
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertIn(self.enter("sudo -n dnf remove -y foo"), self.env.calls())
        self.assertFalse((self.env.home / ".local/bin/foo").exists())
        self.assertFalse(desktop.exists())
        self.assertNotIn("foo", self.env.state()["packages"])
        self.assertNotIn("foo", self.env.state()["commands"])

    def test_menu_entries_are_named_by_their_file_and_never_deleted_by_a_search(self):
        # distrobox-export takes a bare name as text to look for in every menu entry, also the person's own ones, and
        # with --delete it deletes each one it finds. "code" is in "barcode".
        self.rpm_files("/usr/bin/foo", "/usr/share/applications/foo.desktop")
        self.env.run("add", "foo")
        self.env.run("remove", "foo")
        exports = [c.split("distrobox-export ")[1] for c in self.env.calls() if "distrobox-export --app" in c]
        self.assertEqual(exports, ["--app /usr/share/applications/foo.desktop --export-label none"])

    def test_the_window_class_is_the_name_and_not_the_file(self):
        self.rpm_files("/usr/share/applications/foo.desktop")
        entry = self.env.home / ".local/share/applications/nizho-dev-foo.desktop"
        entry.parent.mkdir(parents=True)
        entry.write_text("[Desktop Entry]\nExec=distrobox-enter -n nizho-dev\n"
                         "StartupWMClass=/usr/share/applications/foo.desktop\n")  # as distrobox-export writes it
        self.assertEqual(self.env.run("add", "foo").returncode, 0)
        self.assertIn("\nStartupWMClass=foo\n", entry.read_text())

    def test_a_command_provided_by_another_package_is_found_through_whatprovides(self):
        self.rpm_files("/usr/bin/foo")
        result = self.env.run("add", "cc", FAKE_PROVIDES="gcc")
        self.assertEqual(result.returncode, 0, result.stderr)
        calls = self.env.calls()
        self.assertIn(self.enter("rpm -q --whatprovides cc --qf %{NAME}"), calls)
        self.assertIn(self.enter("rpm -ql gcc"), calls)
        self.assertEqual(self.env.state()["packages"]["cc"]["commands"], ["foo"])

    def test_an_export_without_the_container_name_is_left_alone(self):
        self.env.run("add", "foo")
        mark = self.env.home / ".local/bin/foo"
        mark.parent.mkdir(parents=True, exist_ok=True)
        mark.write_text("# distrobox_binary\n# name: another-box\n")
        self.env.run("remove", "foo")
        self.assertTrue(mark.exists())

    def test_setup_run_for_a_job_prints_done_only_once(self):
        (self.env.dir / "container").unlink()
        out = self.env.run("lang", "go", "--progress").stdout
        self.assertEqual(out.count("progress: done "), 1)
        self.assertTrue(out.strip().splitlines()[-1].startswith("progress: done "))

    def test_remove_of_something_never_added_exits_one(self):
        result = self.env.run("remove", "bash")
        self.assertEqual(result.returncode, 1)
        self.assertIn("was not added to the developer container.", result.stderr)
        self.assertFalse([c for c in self.env.calls() if "dnf remove" in c])

    def test_list_names_languages_and_packages(self):
        self.env.run("lang", "go")
        self.rpm_files("/usr/bin/foo")
        self.env.run("add", "foo")
        data = json.loads(self.env.run("list", "--json").stdout)
        self.assertEqual(data["languages"], ["go"])
        self.assertEqual(data["packages"]["foo"]["commands"], ["foo"])
        self.assertIn("foo: foo", self.env.run("list").stdout)

    def test_update_upgrades_in_the_container(self):
        self.assertEqual(self.env.run("update").returncode, 0)
        self.assertIn(self.enter("sudo -n dnf upgrade -y --refresh"), self.env.calls())

    def test_sigterm_during_dnf_stops_it_and_asks_dnf_to_stop(self):
        proc = subprocess.Popen([sys.executable, "-I", str(SCRIPT), "lang", "go"], stdin=subprocess.DEVNULL,
                                stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True,
                                env={"PATH": f"{self.env.bin}:{self.env.hostbin}", "HOME": str(self.env.home),
                                     "FAKE_LOG": str(self.env.log), "FAKE_DIR": str(self.env.dir),
                                     "NIZHO_DEV_CONTAINER_MARKS": str(self.env.dir / "none"), "FAKE_HANG": "enter"})
        pidfile = self.env.dir / "grandchild"
        for _ in range(100):
            if pidfile.exists() and pidfile.read_text().strip():
                break
            time.sleep(0.05)
        proc.send_signal(signal.SIGTERM)
        _, err = proc.communicate(timeout=20)
        self.assertEqual(proc.returncode, 143)
        self.assertEqual(err.strip().splitlines()[-1], "Stopped.")
        calls = self.env.calls()
        self.assertEqual(calls[-1], "podman exec --user root nizho-dev pkill -INT -x dnf5?")
        self.assertEqual(self.env.state()["languages"], [])


class DnfMappingTest(Prepared):
    def setUp(self):
        super().setUp()
        (self.env.hostbin / "dnf").write_text('#!/bin/sh\nprintf \'%s\\n\' "hostdnf $*" >> "$FAKE_LOG"\n')
        (self.env.hostbin / "dnf").chmod(0o755)
        (self.env.hostbin / "rpm").write_text('#!/bin/sh\ncase " $FAKE_HOST_RPM " in *" $2 "*) exit 0;; esac\nexit 1\n')
        (self.env.hostbin / "rpm").chmod(0o755)

    def test_install_goes_into_the_container_and_says_so_in_one_line(self):
        self.rpm_files("/usr/bin/foo")
        result = self.env.run("dnf", "-y", "install", "foo")
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertIn(self.enter("sudo -n dnf install -y foo"), self.env.calls())
        last = result.stdout.strip().splitlines()[-1]
        self.assertEqual(last, "foo: installed in the developer container, not in the system. "
                               "Commands: foo in ~/.local/bin.")

    def test_install_synonyms_all_add(self):
        for verb in ("in", "reinstall", "localinstall"):
            self.env.log.write_text("")
            self.assertEqual(self.env.run("dnf", verb, "foo").returncode, 0, verb)
            self.assertIn(self.enter("sudo -n dnf install -y foo"), self.env.calls(), verb)

    def test_install_without_a_name_exits_two(self):
        self.assertEqual(self.env.run("dnf", "install").returncode, 2)
        self.assertEqual(self.env.run("dnf").returncode, 2)

    def test_remove_of_a_container_package_removes_it_there(self):
        self.env.run("add", "foo")
        for verb in ("remove", "rm", "erase"):
            self.env.log.write_text("")
            if verb != "remove":
                self.env.run("add", "foo")
                self.env.log.write_text("")
            result = self.env.run("dnf", verb, "foo")
            self.assertEqual(result.returncode, 0, result.stderr)
            self.assertIn(self.enter("sudo -n dnf remove -y foo"), self.env.calls())

    def test_remove_of_a_system_package_explains(self):
        result = self.env.run("dnf", "remove", "bash", FAKE_HOST_RPM="bash", FAKE_NOPROVIDE="bash")
        self.assertEqual(result.returncode, 1)
        self.assertEqual(result.stdout.strip(), "bash is part of Nizho's system image; dnf can't remove it.")
        self.assertFalse([c for c in self.env.calls() if "remove" in c])

    def test_remove_of_something_installed_nowhere_says_so(self):
        result = self.env.run("dnf", "remove", "zzz", FAKE_NOPROVIDE="zzz")
        self.assertEqual(result.returncode, 1)
        self.assertEqual(result.stdout.strip(), "zzz is not installed.")

    def test_remove_finds_a_provided_name_that_rpm_q_does_not_know(self):
        # `rpm -q nodejs` fails in the fake (nodejs is only a provide); --whatprovides answers.
        result = self.env.run("dnf", "remove", "nodejs")
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertNotIn("not installed", result.stdout)
        self.assertIn(self.enter("sudo -n dnf remove -y nodejs"), self.env.calls())

    def test_commands_go_also_when_their_package_is_removed_after_the_language_has_ended(self):
        # g++ goes first and ends the language; gcc, cc and make are still there then, and go one by one.
        self.env.run("lang", "c-cpp")
        gone = self.env.dir / "gone"
        gone.write_text("g++ c++\n")
        self.env.run("dnf", "remove", "gcc-c++")
        self.assertEqual(self.env.state()["languages"], [])
        self.assertTrue((self.env.home / ".local/bin/gcc").exists(), "gcc is still installed")
        gone.write_text("g++ c++ gcc-c++ gcc cc make cmake gdb ninja ninja-build\n")
        self.assertEqual(self.env.run("dnf", "remove", "gcc", FAKE_KEEP="gcc").returncode, 0)
        self.assertEqual(sorted(p.name for p in (self.env.home / ".local/bin").iterdir()), ["git"])
        self.assertEqual(self.env.state()["commands"], {"base": ["git"]})

    def test_remove_gives_dnf_the_packages_own_name(self):
        # dnf5 remove takes a package's name or a file, not a provide: `dnf remove nodejs` finds nothing and ends with 0.
        self.env.run("lang", "node")
        (self.env.dir / "gone").write_text("nodejs\nnpm\nnode\nnpx\n")  # what goes with nodejs22
        self.env.log.write_text("")
        result = self.env.run("dnf", "remove", "nodejs", FAKE_PROVIDES="nodejs22", FAKE_KEEP="nodejs")
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertIn(self.enter("sudo -n dnf remove -y nodejs22"), self.env.calls())
        self.assertNotIn("node", self.env.state()["languages"])

    def test_a_name_that_many_packages_provide_removes_none_of_them(self):
        self.env.run("dnf", "remove", "webclient", FAKE_PROVIDES="curl\nwget")
        self.assertIn(self.enter("sudo -n dnf remove -y webclient"), self.env.calls())

    def test_a_language_that_went_with_another_package_is_not_called_installed(self):
        self.env.run("lang", "c-cpp")
        self.env.run("lang", "rust")
        (self.env.dir / "gone").write_text("rust\ncargo\nrustc\n")  # rust needs a C compiler, so dnf takes it along
        self.assertEqual(self.env.run("dnf", "remove", "gcc").returncode, 0)
        self.assertEqual(self.env.state()["languages"], [])
        self.assertFalse((self.env.home / ".local/bin/cargo").exists())

    def test_remove_of_a_language_package_keeps_commands_still_installed(self):
        self.env.run("lang", "c-cpp")
        (self.env.dir / "gone").write_text("cc\n")
        self.env.log.write_text("")
        result = self.env.run("dnf", "remove", "gcc")
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertIn(self.enter("sudo -n dnf remove -y gcc"), self.env.calls())
        self.assertEqual(self.env.state()["languages"], [])
        self.assertFalse((self.env.home / ".local/bin/gcc").exists())
        self.assertFalse((self.env.home / ".local/bin/cc").exists())
        self.assertTrue((self.env.home / ".local/bin/make").exists())
        self.assertNotIn("gcc", self.env.state()["commands"]["c-cpp"])
        self.assertIn("make", self.env.state()["commands"]["c-cpp"])

    def test_removing_one_package_of_every_java_list_drops_the_language(self):
        self.env.run("lang", "java")
        # maven is in every Java package list, so no list is complete any more.
        self.env.run("dnf", "remove", "maven")
        self.assertNotIn("java", self.env.state()["languages"])

    def test_a_remove_checks_commands_and_packages_in_one_call(self):
        self.env.run("lang", "c-cpp")
        self.env.log.write_text("")
        self.env.run("dnf", "remove", "gcc")
        checks = [c for c in self.env.calls() if " -- sh -c " in c]
        self.assertEqual(len(checks), 1, checks)
        # Names are arguments after "sh", not part of the script text.
        self.assertIn(" sh bin:gcc ", checks[0])
        self.assertIn(" pkg:gcc-c++", checks[0])
        self.assertFalse([c for c in self.env.calls() if c.endswith("-- test -e /usr/bin/gcc")
                          or c.endswith("-- rpm -q --whatprovides gcc-c++")])

    def test_a_group_goes_to_the_container_instead_of_being_rejected(self):
        result = self.env.run("dnf", "install", "@development-tools")
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertIn(self.enter("sudo -n dnf install -y @development-tools"), self.env.calls())
        self.assertEqual(self.env.run("add", "@development-tools").returncode, 0)

    def test_remove_of_a_system_added_package_points_to_system_remove(self):
        state = self.env.state()
        state["system"] = ["htop"]
        (self.env.home / ".local/state/nizho-dev/state.json").write_text(json.dumps(state))
        result = self.env.run("dnf", "remove", "htop", FAKE_NOPROVIDE="htop")
        self.assertIn("nizho-dev system-remove htop", result.stdout)

    def test_upgrade_updates_the_container_and_points_to_system_updates(self):
        for verb in ("upgrade", "update"):
            self.env.log.write_text("")
            result = self.env.run("dnf", verb)
            self.assertEqual(result.returncode, 0, result.stderr)
            self.assertIn(self.enter("sudo -n dnf upgrade -y --refresh"), self.env.calls())
            self.assertEqual(result.stdout.strip().splitlines()[-1], "The system itself is updated in System Updates.")

    def test_upgrade_of_one_package_names_it(self):
        for words, given in ((["upgrade", "htop"], ["htop"]), (["update", "-y", "htop", "git*"], ["htop", "git*"]), (["up", "-x", "foo", "htop"], ["-x", "foo", "htop"])):
            with self.subTest(words):
                self.env.log.write_text("")
                result = self.env.run("dnf", *words)
                self.assertEqual(result.returncode, 0, result.stderr)
                self.assertIn(self.enter(" ".join(["sudo -n dnf upgrade -y --refresh", *given])), self.env.calls())

    def test_search_runs_in_the_container_when_it_exists(self):
        self.env.run("dnf", "search", "ripgrep")
        self.assertIn(self.enter("dnf search ripgrep"), self.env.calls())
        self.assertFalse([c for c in self.env.calls() if c.startswith("hostdnf")])

    def test_search_runs_on_the_host_when_there_is_no_container(self):
        (self.env.dir / "container").unlink()
        self.env.run("dnf", "info", "ripgrep")
        self.assertEqual([c for c in self.env.calls() if c.startswith("hostdnf")], ["hostdnf info ripgrep"])
        self.assertFalse([c for c in self.env.calls() if c.startswith("distrobox")])

    def test_copr_makes_the_container_first_and_runs_there(self):
        (self.env.dir / "container").unlink()
        self.env.run("dnf", "copr", "enable", "x/y")
        calls = self.env.calls()
        self.assertIn(" ".join(CREATE), calls)
        self.assertIn(self.enter("sudo -n dnf copr enable x/y -y"), calls)

    def test_system_upgrade_is_explained_and_runs_nothing(self):
        result = self.env.run("dnf", "system-upgrade", "download", "--releasever=45")
        self.assertEqual(result.returncode, 1)
        self.assertIn("System Updates", result.stdout)
        self.assertEqual([c for c in self.env.calls() if "dnf" in c], [])

    # Without a container: a question must not download one (about 500 MB).

    def without_container(self, *words, **extra):
        (self.env.dir / "container").unlink(missing_ok=True)
        self.env.log.write_text("")
        result = self.env.run("dnf", *words, **extra)
        calls = self.env.calls()
        self.assertFalse([c for c in calls if c.startswith("distrobox")], words)
        return result, [c for c in calls if c.startswith("hostdnf")]

    def test_questions_about_the_package_sources_go_to_the_hosts_dnf(self):
        for words in (["search", "x"], ["se", "x"], ["if", "x"], ["rq", "x"], ["repoinfo"], ["repolist"], ["group", "list"], ["grp", "info", "x"],
                      ["environment", "list"], ["module", "list"], ["changelog", "x"], ["download", "x"], ["instal", "x"], ["help"],
                      ["help", "install"], ["help", "builddep"], ["instal", "install"]):
            with self.subTest(words):
                result, host = self.without_container(*words)
                self.assertEqual((result.returncode, host), (0, ["hostdnf " + " ".join(words)]))

    def test_questions_about_a_container_that_is_not_there_get_one_line(self):
        line = "There is no developer container yet. dnf install makes it."
        for words in (["check-update"], ["check-upgrade"], ["history"], ["history", "list"], ["updateinfo"], ["advisory", "list"], ["check"], ["leaves"],
                      ["needs-restarting"], ["clean", "all"], ["makecache"], ["mc"], ["--refresh", "makecache"], ["copr", "list"], ["autoremove"]):
            with self.subTest(words):
                result, host = self.without_container(*words)
                self.assertEqual((result.returncode, result.stdout.strip(), host), (0, line, []))

    def test_changes_to_a_container_that_is_not_there_say_the_same_and_fail(self):
        for words in (["downgrade", "x"], ["distro-sync"], ["swap", "a", "b"], ["mark", "user", "x"], ["versionlock", "add", "x"], ["group", "remove", "x"],
                      ["history", "undo", "last"], ["copr", "disable", "a/b"]):
            with self.subTest(words):
                result, host = self.without_container(*words)
                self.assertEqual((result.returncode, host), (1, []))
                self.assertIn("There is no developer container yet.", result.stdout)

    def test_update_without_a_container_makes_none(self):
        for words in (["update"], ["upgrade", "--refresh"], ["up", "-y"]):
            with self.subTest(words):
                result, host = self.without_container(*words)
                self.assertEqual((result.returncode, result.stdout.strip(), host), (0, "The system itself is updated in System Updates.", []))

    def test_help_and_version_are_dnfs_own(self):
        for words in (["--version"], ["--help"], ["-h"], ["install", "--help"], ["remove", "-h"], ["copr", "--help"], ["upgrade", "--help"]):
            with self.subTest(words):
                result, host = self.without_container(*words)
                self.assertEqual((result.returncode, host), (0, ["hostdnf " + " ".join(words)]))
        self.env.run("setup")
        self.env.log.write_text("")
        for words in ("--version", "help install"):
            self.env.run("dnf", *words.split())
        self.assertEqual([c for c in self.env.calls() if "dnf" in c], ["hostdnf --version", "hostdnf help install"])

    def test_what_needs_a_container_still_makes_it(self):
        for words in (["copr", "enable", "x/y"], ["config-manager", "setopt", "a=1"], ["builddep", "x"], ["module", "enable", "x"],
                      ["--repo", "fedora", "install", "x"]):
            with self.subTest(words):
                (self.env.dir / "container").unlink(missing_ok=True)
                self.env.log.write_text("")
                self.assertEqual(self.env.run("dnf", *words).returncode, 0)
                self.assertIn(" ".join(CREATE), self.env.calls())

    def test_the_status_of_check_update_is_dnfs_own(self):
        (self.env.bin / "distrobox").write_text("#!/bin/sh\nexit 100\n")  # 100: there are updates
        self.assertEqual(self.env.run("dnf", "check-update").returncode, 100)

    def test_a_question_does_not_wait_for_an_install(self):
        lock = self.env.home / ".local/state/nizho-dev/lock"
        with open(lock, "w") as held:
            fcntl.flock(held, fcntl.LOCK_EX)
            for words in (["--version"], ["install", "--help"], ["check-update"], ["history"], ["repoinfo"]):
                with self.subTest(words):
                    self.assertEqual(self.env.run("dnf", *words, timeout=10).returncode, 0)

    def test_a_reader_that_goes_away_is_no_error(self):
        # dnf search x | head -1: head ends after one line, and the rest goes to nobody.
        (self.env.bin / "distrobox").write_text("#!/bin/sh\ni=0; while [ $i -lt 20000 ]; do echo \"line $i\"; i=$((i+1)); done; : > \"$FAKE_DIR/whole\"\n")
        for words in (["search", "x"], ["update"]):
            with self.subTest(words):
                (self.env.dir / "whole").unlink(missing_ok=True)
                with self.env.start("dnf", *words) as process:
                    process.stdout.readline()
                    process.stdout.close()
                    said = process.stderr.read()
                self.assertEqual((process.returncode, said), (0, ""))
                self.assertTrue((self.env.dir / "whole").exists(), "a change is not cut off in the middle")

    def test_a_home_folder_that_cannot_be_written_is_said_in_one_line(self):
        folder = self.env.home / ".local/state/nizho-dev"
        folder.chmod(0o500)
        self.addCleanup(folder.chmod, 0o700)
        if os.access(folder, os.W_OK):
            self.skipTest("root writes everywhere")
        result = self.env.run("dnf", "install", "x")
        self.assertEqual(result.returncode, 1)
        self.assertRegex(result.stderr, r"\AStopped: Permission denied: .*state.json.tmp\.\n\Z")

    def test_a_dry_run_changes_nothing(self):
        # -y is always added, so an option that says "only try it" must not be dropped.
        self.env.run("dnf", "install", "htop")
        for words in (["install", "--assumeno", "x"], ["--assumeno", "install", "x"], ["install", "--downloadonly", "x"], ["install", "x", "--destdir=/tmp"],
                      ["install", "--offline", "x"], ["install", "--installroot", "/mnt", "x"], ["group", "install", "--assumeno", "x"],
                      ["remove", "--assumeno", "htop"], ["upgrade", "--assumeno"], ["update", "--downloadonly"]):
            with self.subTest(words):
                self.env.log.write_text("")
                result = self.env.run("dnf", *words)
                self.assertEqual(result.returncode, 1, result.stdout)
                self.assertRegex(result.stderr, r"^--[a-z]+ does not work here\. Nothing was changed\.$")
                self.assertEqual([c for c in self.env.calls() if "dnf " in c], [])
        self.assertIn("htop", self.env.state()["packages"])
        self.env.log.write_text("")
        self.env.run("dnf", "distro-sync", "--assumeno")
        self.assertIn(self.enter("sudo -n dnf distro-sync --assumeno"), self.env.calls())

    def test_the_value_of_an_option_is_not_a_package(self):
        for words, given in ((["install", "-x", "foo", "bar"], "install -y -x foo bar"), (["--repo", "fedora", "install", "htop"], "install -y --repo fedora htop"),
                             (["install", "--setopt", "a=b", "htop"], "install -y --setopt a=b htop"), (["install", "-y", "--repo=fedora", "htop"], "install -y --repo=fedora htop"),
                             (["install", "--best", "--", "htop"], "install -y --best htop"), (["upgrade", "--exclude", "kernel"], "upgrade -y --refresh --exclude kernel")):
            with self.subTest(words):
                self.env.log.write_text("")
                self.assertEqual(self.env.run("dnf", *words).returncode, 0)
                self.assertIn(self.enter("sudo -n dnf " + given), self.env.calls())
        self.assertEqual(set(self.env.state()["packages"]), {"bar", "htop"})
        self.env.run("dnf", "remove", "--no-autoremove", "htop")
        self.assertIn(self.enter("sudo -n dnf remove -y --no-autoremove htop"), self.env.calls())

    def test_other_verbs_run_in_the_container(self):
        self.env.run("dnf", "makecache")
        self.assertIn(self.enter("sudo -n dnf makecache -y"), self.env.calls())

    def test_it_refuses_root(self):
        self.assertEqual(self.env.run("dnf", "install", "foo", NIZHO_DEV_EUID="0").returncode, 1)


class VscodeTest(Prepared):
    REPO = ("[code]\nname=Visual Studio Code\nbaseurl=https://packages.microsoft.com/yumrepos/vscode\n"
            "enabled=1\nautorefresh=1\ntype=rpm-md\ngpgcheck=1\n"
            "gpgkey=https://packages.microsoft.com/keys/microsoft.asc\n")

    def test_installs_through_the_container_in_order(self):
        result = self.env.run("vscode")
        self.assertEqual(result.returncode, 0, result.stderr)
        calls = self.env.calls()
        wanted = [self.enter("sudo -n tee /etc/yum.repos.d/vscode.repo"),
                  self.enter("sudo -n rpm --import https://packages.microsoft.com/keys/microsoft.asc"),
                  self.enter("sudo -n dnf install -y code"),
                  self.enter("distrobox-export --app /usr/share/applications/code.desktop --export-label none")]
        positions = [calls.index(w) for w in wanted]
        self.assertEqual(positions, sorted(positions))
        for call in filter(None, calls):  # rpm's --qf ends with a line break
            self.assertTrue(call.startswith(("distrobox enter --no-tty nizho-dev -- ", "podman")), call)

    def test_the_repo_file_text_is_exact_and_checks_signatures(self):
        self.assertEqual(self.REPO, self.read_repo())
        self.assertIn("gpgcheck=1", self.REPO)

    def read_repo(self):
        # The fake tee does not write; ask the tool's own constant instead of a second copy.
        import importlib.machinery
        import importlib.util
        loader = importlib.machinery.SourceFileLoader("nizho_dev", str(SCRIPT))
        module = importlib.util.module_from_spec(importlib.util.spec_from_loader(loader.name, loader))
        loader.exec_module(module)
        return module.VSCODE_REPO

    def test_the_repo_text_reaches_tee_on_stdin(self):
        (self.env.bin / "distrobox").write_text(
            "#!/bin/sh\nprintf '%s\\n' \"distrobox $*\" >> \"$FAKE_LOG\"\n"
            "case \"$*\" in *tee*) while IFS= read -r l; do printf '%s\\n' \"$l\" >> \"$FAKE_DIR/repo\"; done;; esac\n")
        self.env.run("vscode")
        self.assertEqual((self.env.dir / "repo").read_text(), self.REPO)

    def test_state_records_vscode_and_status_shows_it(self):
        self.env.run("vscode")
        self.assertIs(self.env.state()["vscode"], True)
        self.assertEqual(self.env.state()["packages"]["code"], {"commands": ["code"], "apps": ["code"]})
        self.assertIs(json.loads(self.env.run("status", "--json").stdout)["vscode"], True)

    def test_code_is_not_exported_over_a_host_command(self):
        self.env.host_has("code")
        self.env.run("vscode")
        self.assertFalse([c for c in self.env.calls() if "--bin /usr/bin/code" in c])
        self.assertEqual(self.env.state()["packages"]["code"], {"commands": [], "apps": ["code"]})

    def test_a_failed_step_writes_no_state(self):
        for failing in ("every enter fails", "dnf install -y code"):
            result = self.env.run("vscode", FAKE_FAIL="dnf", FAKE_FAIL_DNF="install -y code") \
                if failing.startswith("dnf") else self.env.run("vscode", FAKE_FAIL="enter")
            self.assertEqual(result.returncode, 1, failing)
            self.assertEqual(result.stderr.strip().splitlines()[-1],
                             "Could not install VS Code. Check the network and free disk space.")
            self.assertIs(self.env.state()["vscode"], False)
            self.assertNotIn("code", self.env.state()["packages"])

    def test_an_empty_repo_file_fails_plainly(self):
        result = self.env.run("vscode", FAKE_EMPTY_REPO="1")
        self.assertEqual(result.returncode, 1)
        self.assertIn("Could not install VS Code", result.stderr)
        self.assertIs(self.env.state()["vscode"], False)
        self.assertIn(self.enter("test -s /etc/yum.repos.d/vscode.repo"), self.env.calls())

    def test_a_missing_container_is_made_first(self):
        (self.env.dir / "container").unlink()
        self.assertEqual(self.env.run("vscode").returncode, 0)
        self.assertIn(" ".join(CREATE), self.env.calls())

    def test_the_entry_for_vscode_links_comes_and_goes_with_it(self):
        self.rpm_files("/usr/bin/code", "/usr/share/applications/code-url-handler.desktop", "/usr/share/applications/code.desktop")
        self.assertEqual(self.env.run("vscode").returncode, 0)
        self.assertIn(self.enter("distrobox-export --app /usr/share/applications/code-url-handler.desktop --export-label none"), self.env.calls())
        entry = self.env.home / ".local/share/applications/nizho-dev-code-url-handler.desktop"
        entry.parent.mkdir(parents=True)
        entry.write_text("[Desktop Entry]\nExec=distrobox-enter -n nizho-dev\n")
        self.assertEqual(self.env.run("remove", "code").returncode, 0)
        self.assertFalse(entry.exists())

    def test_removing_code_clears_the_flag(self):
        self.env.run("vscode")
        self.assertEqual(self.env.run("dnf", "remove", "code").returncode, 0)
        self.assertIs(self.env.state()["vscode"], False)


WARNING = ("Adds {names} to Nizho's system image. Updates then run through rpm-ostree and need a restart "
           "to apply. A package that conflicts with a future Nizho update can stop updates until it is removed "
           "(nizho-dev system-remove).")
RPM = b"\xed\xab\xee\xdb rpm"
HELPER = "pkexec /usr/libexec/nizho-system-add"


class SystemAddTest(Prepared):
    def pkexec_calls(self):
        return [c for c in self.env.calls() if c.startswith("pkexec")]

    def test_adds_through_pkexec_after_the_exact_warning(self):
        result = self.env.run("system-add", "htop")
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(self.pkexec_calls(), [f"{HELPER} install htop"])
        self.assertEqual(result.stdout.strip(), WARNING.format(names="htop"))
        self.assertEqual(self.env.state()["system"], ["htop"])

    def test_several_names_are_one_pkexec_call(self):
        result = self.env.run("system-add", "htop", "tmux")
        self.assertEqual(self.pkexec_calls(), [f"{HELPER} install htop tmux"])
        self.assertIn(WARNING.format(names="htop, tmux"), result.stdout)
        self.assertEqual(self.env.state()["system"], ["htop", "tmux"])

    def test_a_rpm_file_is_passed_by_its_real_path_and_named_from_the_file(self):
        (self.env.hostbin / "rpm").write_text("#!/bin/sh\nprintf '%s\\n' \"$FAKE_RPM_NAME\"\n")
        (self.env.hostbin / "rpm").chmod(0o755)
        rpm = self.env.dir / "tool.rpm"
        rpm.write_bytes(RPM)
        link = self.env.dir / "link"
        link.symlink_to(self.env.dir)
        result = self.env.run("system-add", str(link / "tool.rpm"), FAKE_RPM_NAME="tool")
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(self.pkexec_calls(), [f"{HELPER} install {os.path.realpath(rpm)}"])
        self.assertEqual(self.env.state()["system"], ["tool"])

    def test_permission_not_given_is_one_plain_line_and_no_state(self):
        for code in ("126", "127"):
            result = self.env.run("system-add", "htop", FAKE_PKEXEC_EXIT=code)
            self.assertEqual(result.returncode, 3, code)
            self.assertEqual(result.stderr.strip().splitlines()[-1], "Not added: permission was not given.")
            self.assertEqual(self.env.state()["system"], [])

    def test_a_missing_helper_is_not_called_a_refusal(self):
        # pkexec ends with 127 when the helper is not there, before it asks anybody.
        gone = str(self.env.dir / "no-such-helper")
        for command, said in (("system-add", "Not added"), ("system-remove", "Not removed")):
            if command == "system-remove":
                self.assertEqual(self.env.run("system-add", "htop").returncode, 0)
            result = self.env.run(command, "htop", FAKE_PKEXEC_EXIT="127", NIZHO_DEV_SYSTEM_HELPER=gone)
            last = result.stderr.strip().splitlines()[-1]
            self.assertEqual((result.returncode, last), (1, "Nothing was changed: Nizho's helper is missing or could not be started."))
            self.assertNotIn("permission", result.stderr)
            # A closed password window is still a refusal, also then.
            result = self.env.run(command, "htop", FAKE_PKEXEC_EXIT="126", NIZHO_DEV_SYSTEM_HELPER=gone)
            self.assertEqual((result.returncode, result.stderr.strip().splitlines()[-1]), (3, f"{said}: permission was not given."))

    def test_a_failed_install_writes_no_state(self):
        result = self.env.run("system-add", "htop", FAKE_PKEXEC_EXIT="1")
        self.assertEqual(result.returncode, 1)
        self.assertIn("could not be added to the system image", result.stderr)
        self.assertEqual(self.env.state()["system"], [])

    def test_pkexec_keeps_our_stdin_and_session_so_its_password_prompt_works(self):
        env = dict(os.environ)
        env.update({"PATH": f"{self.env.bin}:{self.env.hostbin}", "HOME": str(self.env.home),
                    "FAKE_LOG": str(self.env.log), "FAKE_DIR": str(self.env.dir), "FAKE_PKEXEC_READ": "1",
                    "NIZHO_DEV_CONTAINER_MARKS": str(self.env.dir / "none")})
        result = subprocess.run([sys.executable, "-I", str(SCRIPT), "system-add", "htop"], env=env,
                                input="typed-here\n", capture_output=True, text=True)
        self.assertEqual(result.returncode, 0, result.stderr)
        calls = self.env.calls()
        self.assertIn("stdin=typed-here", calls)
        (sessions,) = [c for c in calls if c.startswith("sessions=")]
        mine, parent = sessions.split("=")[1].split(",")
        self.assertEqual(mine, parent, "pkexec must not start in a new session")

    def test_odd_names_and_files_are_refused_before_pkexec(self):
        for bad in ("a b", "a;b", "../x", "$(x)", "a\nb", "/nope/x.rpm", "/etc/passwd"):
            self.assertEqual(self.env.run("system-add", bad).returncode, 2, bad)
        for option in ("-y", "--best"):
            self.assertEqual(self.env.run("system-add", option).returncode, 2, option)
        self.assertEqual(self.pkexec_calls(), [])

    def test_system_remove_uninstalls_and_clears_the_record(self):
        self.env.run("system-add", "htop", "tmux")
        self.env.log.write_text("")
        result = self.env.run("system-remove", "htop")
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(self.pkexec_calls(), [f"{HELPER} uninstall htop"])
        self.assertEqual(self.env.state()["system"], ["tmux"])

    def test_system_remove_of_something_not_added_this_way_is_refused(self):
        result = self.env.run("system-remove", "bash")
        self.assertEqual(result.returncode, 1)
        self.assertEqual(self.pkexec_calls(), [])

    def test_system_remove_without_permission_keeps_the_record(self):
        self.env.run("system-add", "htop")
        result = self.env.run("system-remove", "htop", FAKE_PKEXEC_EXIT="126")
        self.assertEqual(result.returncode, 3)
        self.assertEqual(self.env.state()["system"], ["htop"])

    def test_nothing_else_ever_calls_pkexec(self):
        self.env.run("dnf", "install", "foo")
        self.env.run("add", "foo")
        self.env.run("lang", "go")
        self.env.run("update")
        self.env.run("vscode")
        self.assertEqual(self.pkexec_calls(), [])

    def test_the_record_survives_a_new_container_and_dnf_remove_points_to_system_remove(self):
        self.env.run("system-add", "htop")
        (self.env.dir / "container").unlink()
        self.env.run("setup")
        self.assertEqual(self.env.state()["system"], ["htop"])
        (self.env.dir / "container").unlink()
        result = self.env.run("dnf", "remove", "htop", FAKE_NOPROVIDE="htop")
        self.assertIn("nizho-dev system-remove htop", result.stdout)

    def test_refuses_root(self):
        self.assertEqual(self.env.run("system-add", "htop", NIZHO_DEV_EUID="0").returncode, 1)
        self.assertEqual(self.pkexec_calls(), [])


class RpmOstreeStatusTest(Prepared):
    DEPLOYMENTS = {"deployments": [
        {"booted": True, "staged": False, "requested-packages": ["htop"], "requested-local-packages": []},
        {"booted": False, "staged": True, "requested-packages": ["htop", "tmux"],
         "requested-local-packages": ["tool-1.0-1.fc44.x86_64", "python3-foo-2.1-3.fc44.noarch"]},
        {"booted": False, "staged": False, "requested-packages": ["old-rollback-only"]},
    ]}

    def write_status(self, data):
        (self.env.dir / "rpmostree.json").write_text(json.dumps(data) + "\n")

    def status(self):
        return json.loads(self.env.run("status", "--json").stdout)["system"]

    def test_status_reads_booted_and_staged_requested_packages(self):
        self.write_status(self.DEPLOYMENTS)
        self.assertEqual(self.status(), {"packages": ["htop", "python3-foo", "tmux", "tool"],
                                         "after_restart": ["python3-foo", "tmux", "tool"],
                                         "source": "rpm-ostree"})

    def test_without_a_staged_deployment_nothing_is_pending(self):
        self.write_status({"deployments": [{"booted": True, "staged": False, "requested-packages": ["htop"]}]})
        self.assertEqual(self.status(), {"packages": ["htop"], "after_restart": [], "source": "rpm-ostree"})

    def test_a_staged_deployment_that_adds_a_package_lists_it_as_pending(self):
        self.write_status({"deployments": [
            {"booted": False, "staged": True, "requested-packages": ["htop"]},
            {"booted": True, "staged": False, "requested-packages": []}]})
        self.assertEqual(self.status(), {"packages": ["htop"], "after_restart": ["htop"], "source": "rpm-ostree"})

    def test_a_staged_deployment_that_drops_a_package_lists_it_as_pending_removal(self):
        self.write_status({"deployments": [
            {"booted": False, "staged": True, "requested-packages": []},
            {"booted": True, "staged": False, "requested-packages": ["htop"]}]})
        self.assertEqual(self.status(), {"packages": [], "after_restart": ["htop"], "source": "rpm-ostree"})

    def test_a_package_already_being_removed_is_not_offered_for_removal_again(self):
        self.write_status({"deployments": [
            {"booted": False, "staged": True, "requested-packages": []},
            {"booted": True, "staged": False, "requested-packages": ["htop"]}]})
        self.assertEqual(self.env.run("system-remove", "htop").returncode, 1)

    def test_status_is_empty_when_nothing_is_layered(self):
        self.write_status({"deployments": [{"booted": True, "staged": False, "requested-packages": []}]})
        self.assertEqual(self.status(), {"packages": [], "after_restart": [], "source": "rpm-ostree"})

    def test_the_record_is_not_trusted_when_rpm_ostree_can_be_read(self):
        self.env.run("system-add", "htop")
        self.write_status({"deployments": [{"booted": True, "requested-packages": []}]})
        self.assertEqual(self.status()["packages"], [])

    def test_the_record_is_used_only_when_rpm_ostree_cannot_be_read(self):
        self.env.run("system-add", "htop")
        self.assertEqual(self.status(), {"packages": ["htop"], "after_restart": [], "source": "record"})
        (self.env.dir / "rpmostree.json").write_text("not json")
        self.assertEqual(self.status()["source"], "record")

    def test_system_remove_accepts_what_rpm_ostree_lists_even_if_nizho_dev_did_not_add_it(self):
        self.write_status(self.DEPLOYMENTS)
        result = self.env.run("system-remove", "tmux")
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertIn(f"{HELPER} uninstall tmux", self.env.calls())

    def test_system_remove_refuses_what_rpm_ostree_does_not_list(self):
        self.env.run("system-add", "htop")
        self.write_status({"deployments": [{"booted": True, "requested-packages": []}]})
        self.env.log.write_text("")
        result = self.env.run("system-remove", "htop")
        self.assertEqual(result.returncode, 1)
        self.assertFalse([c for c in self.env.calls() if c.startswith("pkexec")])

    def test_dnf_remove_of_a_layered_package_points_to_system_remove(self):
        self.write_status(self.DEPLOYMENTS)
        result = self.env.run("dnf", "remove", "tmux", FAKE_NOPROVIDE="tmux")
        self.assertIn("nizho-dev system-remove tmux", result.stdout)


class FullDiskTest(unittest.TestCase):
    def test_every_failed_download_names_the_disk_beside_the_network(self):
        # dnf and podman end the same way for both, and a language is up to a gigabyte.
        text = SCRIPT.read_text()
        failures = re.findall(r'"(\w+)": "([^"]*[Cc]heck[^"]*the network[^"]*)"', text)
        self.assertGreaterEqual(len(failures), 7)
        for key, sentence in failures:
            self.assertIn("free disk space", sentence, key)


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
                         {"container": "missing", "languages": [], "vscode": False, "containers": False, "commands": {},
                          "system": NO_SYSTEM})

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
        self.assertEqual(data, {"container": "missing", "languages": [], "vscode": False, "containers": False, "commands": {},
                          "system": NO_SYSTEM})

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


class ContainersTest(Prepared):
    def shim(self):
        return self.env.home / ".local/bin/docker"

    def test_turns_the_socket_on_then_installs_the_client_and_the_commands(self):
        result = self.env.run("containers")
        self.assertEqual(result.returncode, 0, result.stderr)
        calls = self.env.calls()
        wanted = ["systemctl --user enable --now podman.socket",
                  self.enter("sudo -n dnf install -y podman-remote podman-compose"),
                  self.enter("sudo -n tee /usr/local/bin/podman"),
                  self.enter("sudo -n ln -sfn podman /usr/local/bin/docker")]
        positions = [calls.index(w) for w in wanted]
        self.assertEqual(positions, sorted(positions))
        self.assertIn("Through it they can do what your account can.", result.stdout)
        self.assertEqual(self.shim().read_text().splitlines()[-1], 'exec podman "$@"')
        self.assertTrue(self.env.state()["containers"])
        self.assertTrue(json.loads(self.env.run("status", "--json").stdout)["containers"])

    def test_nothing_changes_in_the_container_when_the_socket_cannot_start(self):
        result = self.env.run("containers", FAKE_SYSTEMCTL_EXIT="1")
        self.assertEqual(result.returncode, 1)
        self.assertFalse([c for c in self.env.calls() if "podman-remote" in c or "/usr/local/bin" in c])
        self.assertFalse(self.shim().exists())

    def test_a_docker_of_the_users_own_is_left_alone(self):
        self.shim().parent.mkdir(parents=True, exist_ok=True)
        self.shim().write_text("mine\n")
        self.assertEqual(self.env.run("containers").returncode, 0)
        self.assertEqual(self.shim().read_text(), "mine\n")
        self.env.run("containers", "off")
        self.assertEqual(self.shim().read_text(), "mine\n")

    def test_no_host_docker_shim_when_the_host_has_docker(self):
        self.env.host_has("docker")
        self.env.run("containers")
        self.assertFalse(self.shim().exists())

    def test_off_undoes_it(self):
        self.env.run("containers")
        result = self.env.run("containers", "off")
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertIn("systemctl --user disable --now podman.socket", self.env.calls())
        self.assertIn(self.enter("sudo -n rm -f /usr/local/bin/podman /usr/local/bin/docker"), self.env.calls())
        self.assertFalse(self.shim().exists())
        self.assertFalse(self.env.state()["containers"])

    def test_a_failure_after_the_socket_is_on_says_that_it_is_on(self):
        result = self.env.run("containers", FAKE_FAIL="dnf")
        self.assertEqual(result.returncode, 1)
        self.assertIn("systemctl --user enable --now podman.socket", self.env.calls())
        self.assertIn("The podman socket is on; to turn it off: nizho-dev containers off", result.stderr)

    def test_vscode_says_how_to_get_dev_containers(self):
        self.assertIn("nizho-dev containers", self.env.run("vscode").stdout)


# A podman that remembers containers, volumes and secrets as files in $FAKE_DIR/db.
FAKE_DB_PODMAN = """#!PYTHON -I
import os, sys
from pathlib import Path
a = sys.argv[1:]
root = Path(os.environ["FAKE_DIR"]) / "db"
for kind in ("container", "volume", "secret", "image", "ports"):
    (root / kind).mkdir(parents=True, exist_ok=True)
with open(os.environ["FAKE_LOG"], "a") as log:
    log.write("podman " + " ".join(a) + "\\n")
if os.environ.get("FAKE_PODMAN_SAYS"):
    print(os.environ["FAKE_PODMAN_SAYS"], file=sys.stderr); sys.exit(int(os.environ["FAKE_PODMAN_EXIT"]))
def have(kind, name):
    return root / kind / name
if a[:2] == ["container", "inspect"]:
    c = have("container", a[-1])
    if not c.exists(): sys.exit(125)
    status, port = c.read_text().split()
    print(status if "Status" in a[3] else port)
elif a[1:2] == ["exists"]:
    sys.exit(0 if have(a[0], a[2]).exists() else 1)
elif a[:2] == ["secret", "create"]:
    have("secret", a[2]).write_text(sys.stdin.read())
elif a[:2] == ["secret", "inspect"]:
    s = have("secret", a[-1])
    if not s.exists(): sys.exit(125)
    print(s.read_text())
elif a[1:2] == ["rm"]:
    have(a[0], a[2]).unlink()
elif a[0] == "pull":
    if int(os.environ.get("FAKE_PULL_FAILS", "0")): sys.exit(int(os.environ["FAKE_PULL_FAILS"]))
    have("image", a[-1]).parent.mkdir(parents=True, exist_ok=True)
    have("image", a[-1]).touch()
elif a[0] == "run":
    if os.environ.get("FAKE_RUN_FAILS"): sys.exit(126)
    name = a[a.index("--name") + 1]
    port = a[a.index("--publish") + 1].split(":")[1]
    have("container", name).write_text("running " + port)
    have("volume", name).touch()
    if not os.environ.get("FAKE_PORT_DEAD"): have("ports", port).touch()
elif a[0] in ("start", "stop", "restart"):
    c = have("container", a[1])
    port = c.read_text().split()[1]
    c.write_text(("exited " if a[0] == "stop" else "running ") + port)
    if a[0] == "stop": have("ports", port).unlink(missing_ok=True)
    elif not os.environ.get("FAKE_PORT_DEAD"): have("ports", port).touch()
elif a[0] == "rm":
    have("container", a[-1]).unlink(missing_ok=True)
elif a[0] == "exec":
    sys.exit(int(os.environ.get("FAKE_PROBE_EXIT", "0")))
elif a[0] == "port":
    print("127.0.0.1:" + have("container", a[1]).read_text().split()[1])
"""


class DatabaseTest(unittest.TestCase):
    def setUp(self):
        self.env = Env(self)
        fake = self.env.bin / "podman"
        fake.write_text(FAKE_DB_PODMAN.replace("PYTHON", sys.executable))
        fake.chmod(0o755)

    def has(self, kind, engine="postgres"):
        return (self.env.dir / "db" / kind / f"nizho-db-{engine}").exists()

    def run_db(self, *args, **extra):
        extra.setdefault("NIZHO_DEV_DB_PORTS", str(self.env.dir / "db/ports"))
        return self.env.run("database", *args, NIZHO_DEV_DB_WAIT="0", **extra)

    def password(self):
        return (self.env.dir / "db/secret/nizho-db-postgres").read_text()

    def typed(self, text):
        """Run remove --delete-data with `text` typed at a real terminal."""
        leader, follower = pty.openpty()
        env = {"PATH": f"{self.env.bin}:{self.env.hostbin}", "HOME": str(self.env.home),
               "FAKE_LOG": str(self.env.log), "FAKE_DIR": str(self.env.dir),
               "NIZHO_DEV_CONTAINER_MARKS": str(self.env.dir / "none")}
        os.write(leader, text.encode())
        result = subprocess.run([sys.executable, "-I", str(SCRIPT), "database", "remove", "postgres",
                                 "--delete-data"], env=env, stdin=follower, capture_output=True, text=True,
                                timeout=30)
        os.close(leader)
        os.close(follower)
        return result

    def test_start_uses_loopback_a_named_volume_and_a_secret(self):
        result = self.run_db("start", "postgres")
        self.assertEqual(result.returncode, 0, result.stderr)
        run = [c for c in self.env.calls() if c.startswith("podman run ")]
        self.assertEqual(run, ["podman run --detach --name nizho-db-postgres --publish 127.0.0.1:5432:5432 "
                               "--volume nizho-db-postgres:/var/lib/postgresql --secret "
                               "nizho-db-postgres,type=env,target=POSTGRES_PASSWORD docker.io/library/postgres:18"])
        self.assertGreaterEqual(len(self.password()), 20)
        self.assertFalse([c for c in self.env.calls() if self.password() in c])
        self.assertIn("postgresql://postgres@127.0.0.1:5432/postgres", result.stdout)

    def test_a_running_database_whose_port_is_dead_is_started_again(self):
        # pasta holds the port. It can be stopped while the container goes on, and podman still says that it runs.
        self.run_db("start", "redis")
        (self.env.dir / "db/ports/6379").unlink()
        self.env.log.write_text("")
        result = self.run_db("start", "redis")
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertIn("podman restart nizho-db-redis", self.env.calls())
        self.assertIn("Redis is running", result.stdout)
        self.env.log.write_text("")
        self.run_db("start", "redis")
        self.assertNotIn("podman restart nizho-db-redis", self.env.calls())

    def test_a_port_that_stays_dead_is_not_called_running(self):
        result = self.run_db("start", "redis", FAKE_PORT_DEAD="1")
        self.assertEqual(result.returncode, 1)
        self.assertNotIn("is running", result.stdout)
        self.assertIn("port 6379 does not answer", result.stderr)
        self.assertTrue(self.has("volume", "redis"))

    def test_podman_that_fails_is_not_taken_for_no_database(self):
        says = "cannot chdir to /var/roothome: Permission denied"
        self.run_db("start", "redis")
        for action in ("start", "stop", "remove", "status"):
            for code in ("1", "125"):
                with self.subTest(action=action, code=code):
                    result = self.run_db(action, "redis", FAKE_PODMAN_SAYS=says, FAKE_PODMAN_EXIT=code)
                    self.assertEqual((result.returncode, result.stdout), (1, ""))
                    self.assertEqual(result.stderr.strip(), "podman failed: " + says)

    def test_the_port_is_really_tried(self):
        with socket.socket() as server:
            server.bind(("127.0.0.1", 0))
            port = str(server.getsockname()[1])
            self.assertEqual(self.run_db("start", "redis", "--port", port, NIZHO_DEV_DB_PORTS=None).returncode, 1)
            server.listen()
            self.assertEqual(self.run_db("start", "redis", NIZHO_DEV_DB_PORTS=None).returncode, 0)

    def service(self, line):
        (self.env.dir / "cgroup").write_text(line + "\n")
        fake = self.env.bin / "systemd-run"
        fake.write_text("#!/bin/sh\nprintf '%s\\n' \"systemd-run $*\" >> \"$FAKE_LOG\"\n"
                        "while [ \"$1\" != -- ]; do shift; done; shift; exec \"$@\"\n")
        fake.chmod(0o755)
        return {"NIZHO_DEV_CGROUP": str(self.env.dir / "cgroup"), "XDG_RUNTIME_DIR": str(self.env.dir)}

    USER = "0::/user.slice/user-1000.slice/user@1000.service/app.slice/"

    def test_the_port_outlives_the_service_that_asked(self):
        # When a service ends, systemd stops all that it started: pasta too, which podman leaves there. conmon has a scope of its own.
        extra = self.service(self.USER + "own.service")
        scope = "systemd-run --user --scope --quiet --collect -- podman "
        self.assertEqual(self.run_db("start", "redis", **extra).returncode, 0)
        self.assertTrue([c for c in self.env.calls() if c.startswith(scope + "run --detach --name nizho-db-redis ")])
        self.run_db("stop", "redis", **extra)
        self.run_db("start", "redis", **extra)
        self.assertIn(scope + "start nizho-db-redis", self.env.calls())

    def test_no_scope_where_nothing_is_stopped(self):
        for line in (self.USER + "app-konsole-1.scope", "0::/user.slice/user-1000.slice/session-2.scope", "0::/system.slice/own.service"):
            with self.subTest(line):
                self.assertEqual(self.run_db("start", "redis", **self.service(line)).returncode, 0)
                self.run_db("remove", "redis")
        self.assertFalse([c for c in self.env.calls() if c.startswith("systemd-run")])

    def test_no_password_on_any_command_line_for_any_engine(self):
        for engine in ("postgres", "mariadb", "redis"):
            self.assertEqual(self.run_db("start", engine).returncode, 0)
            secret = (self.env.dir / f"db/secret/nizho-db-{engine}").read_text()
            self.assertFalse([c for c in self.env.calls() if secret in c], engine)

    SAVES = {"postgres": "podman exec nizho-db-postgres pg_dumpall -U postgres > postgres-databases.sql.new "
                         "&& mv postgres-databases.sql.new postgres-databases.sql",
             "mariadb": "podman exec nizho-db-mariadb sh -c 'MYSQL_PWD=\"$MARIADB_ROOT_PASSWORD\" exec mariadb-dump -u root "
                        "--all-databases' > mariadb-databases.sql.new && mv mariadb-databases.sql.new mariadb-databases.sql",
             "redis": "podman exec nizho-db-redis sh -c 'rm -f /tmp/save.rdb; REDISCLI_AUTH=\"$REDIS_PASSWORD\" redis-cli --rdb "
                      "/tmp/save.rdb >&2 && cat /tmp/save.rdb && rm /tmp/save.rdb' > redis.rdb.new && mv redis.rdb.new redis.rdb"}

    def test_start_says_not_to_rely_on_the_backup_and_how_to_save_the_database(self):
        doc = (SCRIPT.parent.parent / "docs" / "BACKUP.md").read_text()
        section = doc.split("\n## Databases\n")[1].split("\n## ")[0]
        for engine, command in self.SAVES.items():
            with self.subTest(engine):
                # The second start, of a database that is already there, says it too.
                for _ in range(2):
                    said = self.run_db("start", engine).stdout
                    self.assertIn("Do not rely on Nizho's backup for this database. To save it to a file (not tried on Nizho yet):\n"
                                  + command + "\n", said)
                self.assertIn(command + "\n", section)

    def test_a_save_that_fails_keeps_the_last_good_file(self):
        for engine, command in self.SAVES.items():
            with self.subTest(engine), tempfile.TemporaryDirectory() as folder:
                podman = Path(folder) / "podman"
                name = command.rsplit(" ", 1)[1]
                for code, kept in ((0, "whole"), (1, "whole")):
                    podman.write_text(f"#!/bin/sh\nprintf '%s' {'whole' if code == 0 else 'cut'}\nexit {code}\n")
                    podman.chmod(0o755)
                    done = subprocess.run(["/bin/sh", "-c", command], cwd=folder, env={"PATH": f"{folder}:/usr/bin:/bin"})
                    self.assertEqual((done.returncode, (Path(folder) / name).read_text()), (code, kept))

    def test_two_starts_at_once_do_not_take_each_others_container_away(self):
        lock = self.env.home / ".local/state/nizho-dev/lock-postgres"
        self.assertEqual(self.run_db("start", "postgres").returncode, 0)
        with open(lock) as held:  # the first one is still at work
            fcntl.flock(held, fcntl.LOCK_EX)
            with self.assertRaises(subprocess.TimeoutExpired):
                self.run_db("stop", "postgres", timeout=1)
            self.assertIn("running", self.run_db("status", "postgres").stdout)
        self.assertEqual(self.run_db("stop", "postgres").returncode, 0)

    def test_the_redis_server_is_the_first_process_so_that_stop_reaches_it(self):
        # podman stop asks the container's first process only. A shell there does not pass it on: ten seconds, then killed.
        folder = self.env.dir / "image"
        folder.mkdir()
        entry = folder / "docker-entrypoint.sh"
        entry.write_text("#!/bin/sh\necho pid=$$\necho \"args=$*\"\nwhile IFS= read -r l; do echo \"conf=$l\"; done\n")
        entry.chmod(0o755)
        self.assertEqual(self.run_db("start", "redis").returncode, 0)
        argv = next(c for c in self.env.calls() if "podman run" in c)
        self.assertNotIn("s3cret", argv)
        loader = importlib.machinery.SourceFileLoader("nizho_dev", str(SCRIPT))
        module = importlib.util.module_from_spec(importlib.util.spec_from_loader("nizho_dev", loader))
        loader.exec_module(module)
        proc = subprocess.Popen(module.DATABASES["redis"]["command"], stdout=subprocess.PIPE, text=True,
                                env={"PATH": f"{folder}:/usr/bin:/bin", "REDIS_PASSWORD": "s3cret-$x"})
        said = proc.communicate(timeout=10)[0].splitlines()
        self.assertEqual(said, [f"pid={proc.pid}", "args=redis-server -", "conf=requirepass s3cret-$x", "conf=appendonly yes",
                                "conf=dir /data"])

    def test_password_is_printed_on_request(self):
        self.run_db("start", "postgres")
        self.assertEqual(self.run_db("password", "postgres").stdout.strip(), self.password())

    def test_stop_and_start_again_keep_the_password(self):
        self.run_db("start", "postgres")
        first = self.password()
        self.assertEqual(self.run_db("stop", "postgres").returncode, 0)
        self.assertEqual(self.run_db("start", "postgres").returncode, 0)
        self.assertEqual(self.password(), first)
        self.assertIn("podman start nizho-db-postgres", self.env.calls())

    def test_remove_keeps_the_data_and_the_password(self):
        self.run_db("start", "postgres")
        self.assertEqual(self.run_db("remove", "postgres").returncode, 0)
        self.assertEqual((self.has("container"), self.has("volume"), self.has("secret")), (False, True, True))

    def test_delete_data_without_a_terminal_removes_nothing(self):
        self.run_db("start", "postgres")
        result = self.run_db("remove", "postgres", "--delete-data")
        self.assertEqual(result.returncode, 3)
        self.assertEqual((self.has("container"), self.has("volume"), self.has("secret")), (True, True, True))

    def test_delete_data_with_the_wrong_word_removes_nothing(self):
        self.run_db("start", "postgres")
        self.assertEqual(self.typed("yes\n").returncode, 3)
        self.assertEqual((self.has("container"), self.has("volume"), self.has("secret")), (True, True, True))

    def test_delete_data_after_typing_delete(self):
        self.run_db("start", "postgres")
        result = self.typed("delete\n")
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual((self.has("container"), self.has("volume"), self.has("secret")), (False, False, False))

    def test_delete_data_says_that_the_downloaded_image_stays_and_how_to_remove_it(self):
        """Another container may use the image, so it is never removed here; 150 to 460 MB stay."""
        self.run_db("start", "postgres")
        image = self.env.dir / "db/image/docker.io/library/postgres:18"
        self.assertTrue(image.exists(), "the stand-in keeps what was pulled")
        result = self.typed("delete\n")
        self.assertEqual(result.returncode, 0, result.stderr)
        last = result.stdout.strip().splitlines()[-1]
        self.assertEqual(last, "The PostgreSQL image was kept. To remove it: podman rmi docker.io/library/postgres:18")
        self.assertTrue(image.exists(), "never removed without being asked")
        self.assertFalse(any(line.startswith("podman rmi") or line.startswith("podman image rm") for line in self.env.log.read_text().splitlines()))
        # Gone already (removed by hand): nothing is said about it.
        self.run_db("start", "postgres")
        image.unlink()
        again = self.typed("delete\n")
        self.assertEqual(again.returncode, 0, again.stderr)
        self.assertNotIn("image", again.stdout)
        # Only the container is removed: the data stays and uses the image again, so nothing is said either.
        self.run_db("start", "postgres")
        self.assertNotIn("podman rmi", self.run_db("remove", "postgres").stdout)

    def test_data_without_its_password_is_not_started(self):
        self.run_db("start", "postgres")
        self.run_db("remove", "postgres")
        (self.env.dir / "db/secret/nizho-db-postgres").unlink()
        result = self.run_db("start", "postgres")
        self.assertEqual(result.returncode, 1)
        self.assertIn("password record is gone", result.stderr)
        self.assertFalse(self.has("container"))

    def test_another_port_only_when_first_made(self):
        self.assertIn("port 15432", self.run_db("start", "postgres", "--port", "15432").stdout)
        self.assertEqual(self.run_db("start", "postgres", "--port", "15433").returncode, 1)

    def test_a_failed_run_leaves_no_container(self):
        result = self.run_db("start", "postgres", FAKE_RUN_FAILS="1")
        self.assertEqual(result.returncode, 1)
        self.assertIn("Port 5432 may be in use", result.stderr)
        self.assertFalse(self.has("container"))

    def test_a_failed_download_starts_nothing(self):
        result = self.run_db("start", "postgres", FAKE_PULL_FAILS="1")
        self.assertEqual(result.returncode, 1)
        self.assertIn("Could not download the PostgreSQL image.", result.stderr)
        self.assertFalse(self.has("container"))

    def test_a_server_that_never_answers_is_an_error(self):
        result = self.run_db("start", "postgres", FAKE_PROBE_EXIT="1")
        self.assertEqual(result.returncode, 1)
        self.assertIn("did not answer", result.stderr)

    def test_status_and_nothing_there(self):
        self.assertIn("not made", self.run_db("status", "redis").stdout)
        self.assertEqual(self.run_db("stop", "redis").returncode, 0)
        self.assertEqual(self.run_db("remove", "redis", "--delete-data").returncode, 0)
        self.run_db("start", "redis")
        self.assertIn("running, port 6379. Data: kept.", self.run_db("status", "redis").stdout)

    def test_bad_arguments_and_root(self):
        for args in (["start", "mongo"], ["stop", "redis", "--delete-data"], ["stop", "redis", "--port", "7000"],
                     ["start", "redis", "--port", "80"]):
            self.assertEqual(self.run_db(*args).returncode, 2, args)
        self.assertEqual(self.run_db("start", "redis", NIZHO_DEV_EUID="0").returncode, 1)
        self.assertEqual(self.env.calls(), [])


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
