#!/usr/bin/env python3
"""Test system/profile.d/nizho-dnf.sh with fake nizho-dev, dnf and sudo, offline.

    python3 -I scripts/test-dnf-hook.py

The fakes only write their argument lists to a log file and exit with FAKE_EXIT.
"""
import os
import shlex
import shutil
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
        self.tools = self.dir / "tools"  # not /usr/bin: a computer with a real pacman or apt would run it
        self.tools.mkdir()
        for name in ("bash", "sh", "cp", "grep", "env"):
            (self.tools / name).symlink_to(shutil.which(name))
        self.log = self.dir / "log"
        self.log.write_text("")

    def bash(self, script, interactive=True, path=None, **env):
        full = {"PATH": f"{path or self.bin}:{self.tools}", "HOME": str(self.dir), "FAKE_LOG": str(self.log),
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

    # What a maker's website tells the person to type for Fedora

    def test_a_line_with_several_commands(self):
        line = "sudo tee /etc/yum.repos.d/x.repo && sudo dnf install x"
        self.assertEqual(self.bash(line).returncode, 0)
        self.assertEqual(self.calls(), ["sudo tee /etc/yum.repos.d/x.repo", "nizho-dev dnf install x"])
        self.log.write_text("")
        self.assertEqual(self.bash(line, FAKE_EXIT="1").returncode, 1)
        self.assertEqual(self.calls(), ["sudo tee /etc/yum.repos.d/x.repo"])

    def test_the_line_goes_on_after_the_key(self):
        # rpm can't write to the read-only system; ending with its error would stop the rest of the line.
        result = self.bash("sudo rpm --import https://x.org/key.asc && sudo dnf install -y https://x.org/x.rpm")
        self.assertEqual(self.calls(), ["nizho-dev dnf install -y https://x.org/x.rpm"])
        self.assertIn("Nothing was imported: dnf gets the key that the package source names.\n", result.stderr)
        self.log.write_text("")
        self.bash("sudo rpm -qa; sudo rpm -i x.rpm; sudo rpm")
        self.assertEqual(self.calls(), ["sudo rpm -qa", "sudo rpm -i x.rpm", "sudo rpm"])

    def test_only_a_plain_import_of_a_key_is_left_out(self):
        for rest in ("--import key.asc --root /mnt", "--import --dbpath /x key.asc", "--import", "--import=key.asc", "-v --import key.asc"):
            self.log.write_text("")
            self.bash(f"sudo rpm {rest}")
            self.assertEqual(self.calls(), [f"sudo rpm {rest}"])
        self.log.write_text("")
        self.assertEqual(self.bash("sudo rpm --import a.asc https://x.org/b.asc").returncode, 0)
        self.assertEqual(self.calls(), [])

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

    # apt, apt-get, pacman and yay: one line that names the command to use

    def hint(self, line, **more):
        result = self.bash(line, **more)
        said = [l for l in result.stderr.splitlines() if "isn't used" in l or "not found" in l or "syntax" in l]
        self.assertEqual(result.stdout, "")
        return result.returncode, said

    def test_a_plain_install_names_the_dnf_command(self):
        for line, name, package in (("apt install htop", "apt", "htop"), ("apt-get install g++", "apt-get", "g++"),
                                    ("pacman -S python-pip", "pacman", "python-pip"), ("yay -S neovim", "yay", "neovim"),
                                    ("sudo apt install htop", "apt", "htop"), ("sudo pacman -S htop", "pacman", "htop"),
                                    ("apt install htop vim nano", "apt", "htop"), ("apt install 'htop'", "apt", "htop"),
                                    ("apt install htop -y", "apt", "htop")):
            with self.subTest(line):
                self.assertEqual(self.hint(line), (127, [f"{name} isn't used on Nizho. Try: dnf install {package}"]))
        self.assertEqual(self.calls(), [], "nothing is run")

    def test_anything_else_only_names_dnf(self):
        for line in ("apt", "apt update", "apt install", "apt install -y htop", "apt remove htop", "apt install ./a.deb", "apt install a.deb",
                     "apt install htop:i386", "apt install 'a b'", "apt install 'x; rm -rf y'", "apt install '$(id)'", "apt install '%s%n'",
                     "apt install $'a\\nb'", "apt install $'\\e[31mred'", "apt install ''", "apt install é", "apt install " + "a" * 100000):
            with self.subTest(line[:40]):
                self.assertEqual(self.hint(line), (127, ["apt isn't used on Nizho. Use dnf."]))
        self.assertEqual(self.hint("pacman -Syu"), (127, ["pacman isn't used on Nizho. Use dnf."]))
        self.assertEqual(self.hint("pacman install htop"), (127, ["pacman isn't used on Nizho. Use dnf."]))
        self.assertEqual(self.hint("sudo yay"), (127, ["yay isn't used on Nizho. Use dnf."]))
        self.assertEqual(self.calls(), [])

    def test_a_real_command_of_that_name_is_run(self):
        # It is there before the shell starts, or comes while the shell is open (nizho-dev puts commands into ~/.local/bin).
        later = f"cp {shlex.quote(str(self.bin / 'dnf5'))} {shlex.quote(str(self.bin / 'apt'))}"
        self.bash(f"{later}; apt install x; sudo apt install y")
        self.assertEqual(self.calls(), ["dnf5 install x", "sudo apt install y"])
        self.log.write_text("")
        self.assertEqual(self.bash("type -t apt").stdout.split(), ["file"])

    def test_the_persons_own_function_or_alias_wins(self):
        for own in ("apt() { echo mine; }", "alias apt='echo mine'"):
            for order in (f"{own}\nsource {shlex.quote(str(HOOK))}", f"source {shlex.quote(str(HOOK))}\n{own}\nsource {shlex.quote(str(HOOK))}"):
                with self.subTest(order):
                    self.log.write_text("")
                    rc = self.dir / "rc"
                    rc.write_text(order + "\n")
                    result = subprocess.run(["bash", "--rcfile", str(rc), "-i"], input="apt install x\nsudo apt install y\nexit 0\n", capture_output=True, text=True,
                                            env={"PATH": f"{self.bin}:{self.tools}", "HOME": str(self.dir), "FAKE_LOG": str(self.log),
                                                 "NIZHO_DNF_MARKS": str(self.dir / "none")})
                    self.assertIn("mine", result.stdout)
                    self.assertNotIn("isn't used", result.stderr)
                    self.assertNotIn("syntax", result.stderr)
                    self.assertEqual(self.calls(), ["sudo apt install y"])

    def test_read_again_with_the_persons_own_aliases(self):
        # `source ~/.bashrc` reads this file a second time, and then the aliases are there already.
        for alias, line, want in (("alias dnf='sudo dnf'", "dnf install x", "nizho-dev dnf install x"), ("alias sudo='sudo -E'", "sudo ls", "sudo -E ls"),
                                  ("alias dnf5='dnf5 -q'", "dnf5 info x", "nizho-dev dnf -q info x"), ("alias yum='dnf'", "yum info x", "nizho-dev dnf info x")):
            with self.subTest(alias):
                self.log.write_text("")
                rc = self.dir / "rc"
                rc.write_text(f"{alias}\nsource {shlex.quote(str(HOOK))}\n")
                result = subprocess.run(["bash", "--rcfile", str(rc), "-i"], input=line + "\nexit 0\n", capture_output=True, text=True,
                                        env={"PATH": f"{self.bin}:{self.tools}", "HOME": str(self.dir), "FAKE_LOG": str(self.log), "NIZHO_DNF_MARKS": str(self.dir / "none")})
                self.assertNotIn("syntax error", result.stderr)
                self.assertEqual(self.calls(), [want])

    def test_sudo_with_options_or_after_unset_is_the_real_sudo(self):
        self.bash("sudo -E apt install x; unset -f apt; sudo apt install y")
        self.assertEqual(self.calls(), ["sudo -E apt install x", "sudo apt install y"])

    def test_no_hint_in_scripts_containers_or_with_the_real_dnf(self):
        mark = self.dir / "containerenv"
        mark.write_text("")
        for more in ({"interactive": False}, {"NIZHO_DNF_MARKS": str(mark)}, {"NIZHO_DNF": "host"}, {"path": self.bare}):
            with self.subTest(str(more)):
                code, said = self.hint("apt install x", **more)
                self.assertEqual(code, 127)
                self.assertFalse([l for l in said if "isn't used" in l])
        script = self.dir / "s.sh"
        script.write_text("apt install x\n")
        self.assertNotIn("isn't used", self.bash(f"bash {shlex.quote(str(script))}").stderr)

    def test_posix_mode_and_strict_shells(self):
        env = {"PATH": f"{self.bin}:{self.tools}", "HOME": str(self.dir), "FAKE_LOG": str(self.log), "NIZHO_DNF_MARKS": str(self.dir / "none")}
        for options, line in ((["--posix"], "apt install x"), ([], "set -u; apt install x"), ([], "set -u; apt"), ([], "set -o posix; apt-get install x")):
            with self.subTest(options=options, line=line):
                result = subprocess.run(["bash", *options, "--norc", "--noprofile", "-i", "-c", f". {shlex.quote(str(HOOK))}; {line}"], env=env,
                                        capture_output=True, text=True, stdin=subprocess.DEVNULL)
                self.assertEqual(result.returncode, 127)
                self.assertIn("isn't used on Nizho.", result.stderr)
                self.assertNotIn("identifier", result.stderr)
                self.assertNotIn("unbound", result.stderr)

    def test_the_default_markers_are_the_container_files(self):
        self.assertIn("/run/.containerenv:/run/.toolboxenv", HOOK.read_text())

    def test_sourcing_under_set_u_is_quiet_and_works(self):
        for script in ("set -u; source HOOK; dnf install x; sudo ls; sudo", "set -eu; source HOOK; sudo dnf remove y"):
            self.log.write_text("")
            result = subprocess.run(
                ["bash", "--norc", "--noprofile", "-i", "-c", script.replace("HOOK", shlex.quote(str(HOOK)))],
                env={"PATH": f"{self.bin}:{self.tools}", "HOME": str(self.dir), "FAKE_LOG": str(self.log),
                     "NIZHO_DNF_MARKS": str(self.dir / "none")},
                capture_output=True, text=True, stdin=subprocess.DEVNULL)
            self.assertEqual(result.returncode, 0, result.stderr)
            self.assertNotIn("unbound", result.stderr)
            self.assertTrue(self.calls())

    def test_the_hook_leaves_no_variables_behind(self):
        result = self.bash("compgen -v | grep -c nizho_dnf")
        self.assertEqual(result.stdout.strip(), "0")

    def test_sh_sourcing_it_returns_quietly(self):
        result = subprocess.run(["sh", "-c", f". {shlex.quote(str(HOOK))}"], env={"PATH": f"{self.bin}:{self.tools}"},
                                capture_output=True, text=True)
        self.assertEqual((result.returncode, result.stdout, result.stderr), (0, "", ""))

    def test_the_file_is_not_executable_and_parses(self):
        self.assertFalse(os.access(HOOK, os.X_OK))
        self.assertEqual(subprocess.run(["bash", "-n", str(HOOK)]).returncode, 0)


if __name__ == "__main__":
    unittest.main()
