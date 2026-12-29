#!/usr/bin/env python3
"""One Containerfile for this Fedora and the next one: the steps that must do the same on both.

    python3 -I scripts/test-next-fedora.py

The steps run on small stand-in trees, laid out as Fedora 44 and as Fedora 45. Needs systemctl for the first group
(skipped without it). That the whole image builds on Fedora 45 is shown by the workflow "Next Fedora" only.
"""
import importlib.util
import os
import re
import shutil
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
CONTAINERFILE = (ROOT / "Containerfile").read_text()


def load(path):
    spec = importlib.util.spec_from_file_location(path.stem, path)
    module = importlib.util.module_from_spec(spec)
    sys.dont_write_bytecode = True
    spec.loader.exec_module(module)
    return module


def step(word):
    """The one RUN step that has this word, as the shell gets it."""
    steps = [s for s in re.findall(r"^RUN ((?:[^\n]*\\\n)*[^\n]*)\n", CONTAINERFILE, re.M) if word in s]
    assert len(steps) == 1, f"{len(steps)} steps with {word}"
    return steps[0].replace("\\\n", "")


@unittest.skipUnless(shutil.which("systemctl"), "systemctl not installed")
class SetupScreenStarts(unittest.TestCase):
    """The first start signs the setup account in through getty@tty1. Fedora 45 puts kmscon there instead."""

    GETTY = "[Service]\nExecStart=/bin/true\n[Install]\nWantedBy=getty.target\nDefaultInstance=tty1\n"
    KMSCON = ("[Unit]\nConflicts=getty@%i.service\n[Service]\nExecStart=/bin/true\n"
              "[Install]\nWantedBy=getty.target\nDefaultInstance=tty1\nAlias=autovt@.service\n")

    def tree(self, new):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        root = Path(tmp.name)
        units, presets = root / "usr/lib/systemd/system", root / "usr/lib/systemd/system-preset"
        for folder in (units, presets, root / "etc/systemd/system", root / "bin"):
            folder.mkdir(parents=True)
        (units / "getty@.service").write_text(self.GETTY + ("Alias=autovt@.service\n" if new else ""))
        (presets / "90-default.preset").write_text(
            "enable kmsconvt@.service\ndisable getty@.service\n" if new else "enable getty@.service\n")
        if new:
            (units / "kmsconvt@.service").write_text(self.KMSCON)
        (presets / "99-default-disable.preset").write_text("disable *\n")
        (root / "bin/systemctl").write_text(f'#!/bin/sh\nexec {shutil.which("systemctl")} --root={root} "$@"\n')
        (root / "bin/systemctl").chmod(0o755)
        self.ctl(root, "preset-all")
        return root

    def ctl(self, root, *words):
        return subprocess.run([root / "bin/systemctl", *words], check=True, capture_output=True, text=True)

    def on_tty1(self, root):
        return sorted(p.name for p in (root / "etc/systemd/system/getty.target.wants").iterdir())

    def test_the_stand_in_behaves_like_fedora_45(self):
        self.assertEqual(self.on_tty1(self.tree(new=True)), ["kmsconvt@tty1.service"])

    def test_the_setup_account_is_signed_in_on_both(self):
        for new in (False, True):
            with self.subTest(fedora=45 if new else 44):
                root = self.tree(new)
                text = re.sub(r"(?<=[ >])/(usr|etc)/", rf"{root}/\1/", step("kmsconvt@"))
                run = subprocess.run(["sh", "-ec", text], capture_output=True, text=True,
                                     env={"PATH": f"{root}/bin:{os.environ['PATH']}"})
                self.assertEqual(run.returncode, 0, run.stderr)
                self.assertEqual(self.on_tty1(root), ["getty@tty1.service"])
                # And it stays so when presets are applied again, as after a reset of /etc.
                shutil.rmtree(root / "etc/systemd/system")
                (root / "etc/systemd/system").mkdir()
                self.ctl(root, "preset-all")
                self.assertEqual(self.on_tty1(root), ["getty@tty1.service"])


class NewerKernel(unittest.TestCase):
    """newer-kernel.sh with stand-ins for rpm, gpg and curl. The stand-in rpm is as strict as the release it plays."""

    STANDINS = {
        "rpm": """case "$*" in
            *-qf*kernel-core) if [ -d "$ROOT/usr/lib/modules/7.4.0-1.fc46.x86_64" ]; then echo 7.4.0-1.fc46; else echo 7.3.1-200.fc44; fi ;;
            *--eval*) echo -1 ;;
            -qa*) printf 'kernel\\nkernel-core\\n' ;;
            -e*) ;;
            *' -i '* | '-i '*) case "$STRICT $*" in yes*nosignature*) ;; yes*) echo "package was not signed by a known key" >&2; exit 1 ;; esac
                 mkdir -p "$ROOT/usr/lib/modules/7.4.0-1.fc46.x86_64"; echo k > "$ROOT/usr/lib/modules/7.4.0-1.fc46.x86_64/vmlinuz" ;;
            *) echo "rpm: $*" >&2; exit 9 ;; esac""",
        "rpmkeys": """case "$*" in
            *--import*) for last; do :; done; [ -s "$last" ] || { echo "no key $last" >&2; exit 1; } ;;
            *--checksig*) for last; do :; done; echo "$last: $SAYS" ;; esac""",
        "gpg": "echo pub:-:4096:1:0123456789ABCDEF:::",
        "curl": 'while [ $# -gt 0 ]; do [ "$1" != -o ] || echo package > "$2"; shift; done',
        "depmod": "exit 0",
    }

    def run_script(self, keys, strict, says="digests signatures OK"):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        root = Path(tmp.name)
        for folder in ("bin", "boot", "usr/lib/modules/7.3.1-200.fc44.x86_64", keys):
            (root / folder).mkdir(parents=True)
        (root / keys / "RPM-GPG-KEY-fedora-46-primary").write_text("key\n")
        for name, text in self.STANDINS.items():
            (root / "bin" / name).write_text("#!/bin/sh\n" + text + "\n")
            (root / "bin" / name).chmod(0o755)
        (root / "want").write_text("7.4.0-1.fc46  # a fix\n")
        script = re.sub(r"(?<![\w./}])/(usr/lib/modules|usr/share/pki|etc/pki|boot)\b", rf"{root}/\1",
                        (ROOT / "system/kernel/newer-kernel.sh").read_text())
        run = subprocess.run(["bash", "-c", script, "newer-kernel.sh", root / "want"], capture_output=True, text=True,
                             env={"PATH": f"{root}/bin:{os.environ['PATH']}", "ROOT": str(root), "SAYS": says,
                                  "STRICT": "yes" if strict else ""})
        return run, sorted(p.name for p in (root / "usr/lib/modules").iterdir())

    def test_it_finds_the_key_and_installs_on_both(self):
        for keys, strict in (("etc/pki/rpm-gpg", False), ("usr/share/pki/rpm-gpg", True)):
            with self.subTest(keys=keys):
                run, kernels = self.run_script(keys, strict)
                self.assertEqual(run.returncode, 0, run.stderr)
                self.assertEqual(kernels, ["7.4.0-1.fc46.x86_64"])

    def test_a_package_without_a_good_signature_is_refused_on_both(self):
        for keys, strict in (("etc/pki/rpm-gpg", False), ("usr/share/pki/rpm-gpg", True)):
            for says in ("digests OK", "digests SIGNATURES NOT OK"):
                with self.subTest(keys=keys, says=says):
                    run, kernels = self.run_script(keys, strict, says)
                    self.assertNotEqual(run.returncode, 0)
                    self.assertIn("is not signed by Fedora 46", run.stderr)
                    self.assertEqual(kernels, ["7.3.1-200.fc44.x86_64"])


TRIAL = ROOT / "scripts/next-fedora/next_fedora.py"
GO_ON = ROOT / "scripts/next-fedora/go-on.sh"


class GoesOn(unittest.TestCase):
    """go-on.sh, the shell of every step in the weekly trial build."""

    def go_on(self, command, **env):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.dir = Path(tmp.name)
        (self.dir / "dnf").write_text("""#!/bin/sh
            [ -e "$NIZHO_GO_ON_DNF/90-next-fedora.conf" ] && { echo "$@" > "$HERE/installed"; exit "${REST:-0}"; }
            case "$*" in *gone*) echo "Failed to resolve the transaction:"; echo "No match for argument: gone-1"
                echo "No match for argument: gone-2"; exit 1 ;; esac""")
        (self.dir / "dnf").chmod(0o755)
        run = subprocess.run(["sh", GO_ON, command], capture_output=True, text=True, timeout=60,
                             env={"PATH": f"{self.dir}:{os.environ['PATH']}", "HERE": str(self.dir),
                                  "NIZHO_GO_ON_DNF": str(self.dir / "conf"), **env})
        self.assertEqual(run.returncode, 0, run.stderr)
        return run.stdout, [l.split("\t")[1:] for l in run.stdout.splitlines() if l.startswith("next-fedora\t")]

    def test_a_good_step_says_nothing_of_its_own(self):
        self.assertEqual(self.go_on(": line 7; echo hello"), ("hello\n", []))

    def test_a_failed_step_is_noted_and_the_build_goes_on(self):
        out, notes = self.go_on(": line 12; echo start; echo 'x.cpp:3: error: no such thing' >&2; echo make failed; exit 2; echo never")
        self.assertIn("start\n", out)
        self.assertNotIn("never", out)
        self.assertEqual(notes, [["12", "2", "x.cpp:3: error: no such thing ... make failed"]])

    def test_a_check_without_words_is_noted_too(self):
        self.assertEqual(self.go_on(": line 3; true && \\\n [ -e /no/such/file ]")[1], [["3", "1", "the step failed without a message"]])

    def test_a_step_that_hangs_is_ended(self):
        self.assertEqual(self.go_on(": line 4; sleep 50", NIZHO_GO_ON_LIMIT="1")[1], [["4", "124", "not done in the time a step has"]])

    def test_a_program_left_running_does_not_hold_the_build(self):
        self.assertEqual(self.go_on(": line 5; sleep 20 & echo $! > $HERE/pid")[1], [])
        os.kill(int((self.dir / "pid").read_text()), 15)

    def test_packages_that_are_gone_are_named_and_the_others_installed(self):
        _, notes = self.go_on(": line 9; dnf install -y bash gone-1 gone-2")
        self.assertEqual(notes, [["9", "1", "this Fedora has no package: gone-1 gone-2 "]])
        self.assertEqual((self.dir / "installed").read_text(), "install -y bash gone-1 gone-2\n")
        self.assertEqual(list((self.dir / "conf").iterdir()), [], "the next step would skip packages without a word")

    def test_it_says_when_the_rest_fails_as_well(self):
        notes = self.go_on(": line 9; dnf install -y gone-1", REST="1")[1]
        self.assertEqual([n[0] for n in notes], ["9", "9"])
        self.assertIn("without what is missing", notes[1][2])


class TrialBuild(unittest.TestCase):
    """The copy of the Containerfile that the weekly run builds. That podman runs it needs the workflow."""

    def trial(self, text=CONTAINERFILE, release=45):
        return load(TRIAL).trial(text, release)

    def test_nothing_of_the_real_one_is_lost_or_changed(self):
        added = re.compile(r"COPY --chmod=755 scripts/next-fedora/go-on\.sh /usr/bin/nizho-go-on\n|SHELL \[.*\]\n|"
                           r"RUN \[ -[en] .*was not made.*\n")
        back = re.sub(r": line [0-9]+; ", "", added.sub("", self.trial()))
        self.assertEqual(back.replace("ARG FEDORA_VERSION=45", "ARG FEDORA_VERSION=44"), CONTAINERFILE)

    def test_every_step_goes_on_and_knows_its_line(self):
        copy, lines = self.trial(), CONTAINERFILE.splitlines()
        steps = [w for _, w in load(TRIAL).instructions(copy) if w.startswith("RUN") and "was not made" not in w]
        self.assertEqual(len(steps), len(re.findall(r"^RUN\b", CONTAINERFILE, re.M)))
        for whole in steps:
            line = int(re.search(r": line ([0-9]+); ", whole)[1])
            self.assertTrue(lines[line - 1].startswith("RUN"), line)
            # podman drops the comment lines inside a step and joins the rest.
            command = re.sub(r"(?m)^\s*#.*\n", "", whole[whole.index(": line "):]).replace("\\\n", "")
            self.assertEqual(subprocess.run(["sh", "-n", "-c", command]).returncode, 0, line)
        with_steps = [i for _, i in load(TRIAL).stages(copy).values() if i != "scratch"]
        self.assertEqual(copy.count("\nSHELL "), len(with_steps))

    def test_what_a_later_stage_takes_is_there_even_when_it_was_not_built(self):
        with tempfile.TemporaryDirectory() as tmp:
            text = (f"ARG FEDORA_VERSION=44\nFROM fedora:44 AS one\nRUN false\nFROM scratch AS two\nCOPY --from=one {tmp}/a/prog /prog\n"
                    f"COPY --from=one {tmp}/dir/ /\nFROM base\nCOPY --from=two / /\n"
                    f"RUN --mount=type=bind,from=one,source={tmp}/rpms,target=/x \\\n  true\n")
            (Path(tmp) / "rpms").mkdir()
            made = [w for _, w in load(TRIAL).instructions(self.trial(text)) if "was not made" in w]
            self.assertEqual(len(made), 1)
            said = subprocess.run(["sh", "-ec", made[0][4:]], capture_output=True, text=True).stdout
            self.assertTrue((Path(tmp) / "a/prog").is_file() and (Path(tmp) / "dir").is_dir() and (Path(tmp) / "rpms").is_dir())
            self.assertEqual(said.count("was not made"), 3)
            self.assertTrue(all(list((Path(tmp) / d).iterdir()) for d in ("dir", "rpms")), "podman stops at an empty folder")

    def test_the_real_ones_are_all_prepared(self):
        copy = self.trial()
        for path in ("/out/vara", "/quick/", "/out/paste/", "/build/target/release/nizho-settings"):
            self.assertIn(f"{path} was not made", copy)

    def test_a_step_it_cannot_read_ends_it(self):
        with self.assertRaises(ValueError):
            self.trial('ARG FEDORA_VERSION=44\nFROM a\nRUN ["true"]\n')


class Report(unittest.TestCase):
    def report(self, log, code):
        line = next(n for n, l in enumerate(CONTAINERFILE.splitlines(), 1) if l.startswith("RUN systemctl set-default"))
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        (Path(tmp.name) / "log").write_text(log.replace("LINE", str(line)))
        run = subprocess.run(["python3", "-I", TRIAL, "report", "45", Path(tmp.name) / "log", code], capture_output=True, text=True,
                             env={"PATH": os.environ["PATH"], "GITHUB_STEP_SUMMARY": f"{tmp.name}/page"})
        self.assertEqual(run.stderr, "")
        return run.returncode, (Path(tmp.name) / "page").read_text()

    def test_all_good(self):
        code, page = self.report("STEP 1\nfine\n", "0")
        self.assertEqual(code, 0)
        self.assertIn("every step went through", page)
        self.assertIn("No part was left out", page)

    def test_every_failed_step_is_listed_with_its_place(self):
        code, page = self.report("next-fedora\tLINE\t1\tfirst thing\nx\nnext-fedora\t5\t2\ta | `b` ::set-output\n"
                                 "next-fedora\tLINE\t1\tsecond thing\n", "0")
        self.assertEqual(code, 1)
        self.assertIn("2 steps failed", page)
        self.assertRegex(page, r"\| [0-9]+ \| the image \| `systemctl set-default multi-user.target` \| `first thing; second thing` \|")
        self.assertIn("a / 'b' : :set-output", page)

    def test_a_part_that_is_left_out_is_listed_and_is_no_error(self):
        code, page = self.report("::warning::left out of this image: wheel (error: no x)\n", "0")
        self.assertEqual(code, 0)
        self.assertRegex(page, r"\(`wheel`\) \| `error: no x` \|")

    def test_a_build_that_ended_early_never_looks_complete(self):
        for code, words in (("125", "no such image"), ("124", "The time was over"), ("", "no such image")):
            with self.subTest(code=code):
                result, page = self.report("Error: no such image\n", code)
                self.assertEqual(result, 1)
                self.assertIn("did not get to its end", page)
                self.assertIn(words, page)
                self.assertNotIn("No part was left out", page)


class WeeklyRun(unittest.TestCase):
    TEXT = (ROOT / ".github/workflows/next-fedora.yml").read_text()

    def test_it_can_publish_nothing(self):
        self.assertRegex(self.TEXT, r"(?m)^permissions:\n  contents: read\n\n")
        self.assertEqual(self.TEXT.count("permissions:"), 1)
        for word in ("secrets.", "GITHUB_TOKEN", " login", " push", "skopeo", "cosign", "docker://"):
            self.assertNotIn(word, self.TEXT)

    def test_only_this_run_uses_the_copy_that_goes_on(self):
        users = [p.name for p in (ROOT / ".github/workflows").iterdir() if "next_fedora.py copy" in p.read_text()]
        self.assertEqual(users, ["next-fedora.yml"])
        self.assertNotIn("go-on", CONTAINERFILE)

    def test_it_has_an_end_and_the_summary_comes_always(self):
        self.assertRegex(self.TEXT, r"timeout --kill-after=60 \d+m podman build")
        self.assertRegex(self.TEXT, r"--format docker")           # podman follows SHELL only then
        self.assertRegex(self.TEXT, r"(?s)- name: Summary\n        if: always\(\).*next_fedora\.py report")
        minutes = {k: int(v) for k, v in re.findall(r"(kill-after=60|timeout-minutes:) (\d+)", self.TEXT)}
        self.assertLess(minutes["kill-after=60"] + 20, minutes["timeout-minutes:"])


if __name__ == "__main__":
    unittest.main()
