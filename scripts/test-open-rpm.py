#!/usr/bin/env python3
"""Test system/nizho-open-rpm (everything except drawing the dialogs) with a fake rpm, offline.

    python3 -I scripts/test-open-rpm.py

rpm -qp is replaced by a function that returns canned answers; no real package or program is run.
"""
import importlib.machinery
import importlib.util
import os
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path
from types import SimpleNamespace

ROOT = Path(__file__).resolve().parent.parent
SCRIPT = ROOT / "system" / "nizho-open-rpm"
DEV = ROOT / "system" / "nizho-dev"
DESKTOP = ROOT / "desktop" / "desktop-files" / "org.nizho.rpm.desktop"
os.environ["NIZHO_OPEN_RPM_DEV"] = str(DEV)


def load(path, name):
    loader = importlib.machinery.SourceFileLoader(name, str(path))
    module = importlib.util.module_from_spec(importlib.util.spec_from_loader(name, loader))
    loader.exec_module(module)
    return module


M = load(SCRIPT, "nizho_open_rpm")
DEV_MODULE = load(DEV, "nizho_dev_for_test")


def fake_rpm(head="htop\t3.3.0-1.fc44\tInteractive process viewer\n", files="/usr/bin/htop\n", fail=False):
    def run(cmd):
        assert cmd[0] == "rpm" and cmd[1] in ("-qp", "-qpl"), cmd
        if fail:
            return SimpleNamespace(returncode=1, stdout="")
        return SimpleNamespace(returncode=0, stdout=head if cmd[1] == "-qp" else files)
    return run


class PlanTest(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.dir = Path(tmp.name)
        self.rpm = self.dir / "htop.rpm"
        self.rpm.write_text("x")

    def test_a_package_with_a_menu_entry(self):
        files = "/usr/bin/code\n/usr/share/applications/code.desktop\n/usr/lib/x\n"
        what, info = M.plan(str(self.rpm), fake_rpm(files=files))
        self.assertEqual(what, "ask")
        self.assertEqual((info["name"], info["version"], info["summary"]),
                         ("htop", "3.3.0-1.fc44", "Interactive process viewer"))
        self.assertEqual(info["apps"], ["code"])
        self.assertEqual(info["commands"], ["code"])

    def test_a_package_without_a_menu_entry_lists_commands(self):
        what, info = M.plan(str(self.rpm), fake_rpm(files="/usr/bin/b\n/usr/bin/a\n"))
        self.assertEqual((what, info["apps"], info["commands"]), ("ask", [], ["a", "b"]))
        self.assertEqual(M.done_text(info), "htop is installed in your developer container.\nCommands: a, b.")

    def test_done_text_for_an_app_has_no_command_list(self):
        info = {"name": "code", "apps": ["code"], "commands": ["code"]}
        self.assertEqual(M.done_text(info), "code is installed in your developer container.")

    def test_rpm_qp_failing_means_not_a_package(self):
        self.assertEqual(M.plan(str(self.rpm), fake_rpm(fail=True)), ("invalid", None))

    def test_rpm_missing_on_the_host_means_not_a_package(self):
        def run(cmd):
            raise FileNotFoundError("rpm")
        self.assertEqual(M.plan(str(self.rpm), run), ("invalid", None))

    def test_a_missing_file(self):
        self.assertEqual(M.plan(str(self.dir / "nope.rpm"), fake_rpm()), ("missing", None))

    def test_a_file_that_is_not_named_rpm(self):
        other = self.dir / "a.txt"
        other.write_text("x")
        self.assertEqual(M.plan(str(other), fake_rpm()), ("invalid", None))

    def test_an_upper_case_extension_is_fine(self):
        big = self.dir / "HTOP.RPM"
        big.write_text("x")
        self.assertEqual(M.plan(str(big), fake_rpm())[0], "ask")

    def test_names_with_spaces_or_a_leading_dash_are_refused(self):
        for name in ("a b", "-rf", "-x", "a;b", "$(x)", "", "../x", "a/b"):
            head = f"{name}\t1-1\tS\n"
            self.assertEqual(M.plan(str(self.rpm), fake_rpm(head=head)), ("invalid", None), name)

    def test_a_summary_with_tabs_stays_in_the_summary(self):
        what, info = M.plan(str(self.rpm), fake_rpm(head="p\t1-1\ta\tb\n"))
        self.assertEqual(info["summary"], "a\tb")


class ArgvTest(unittest.TestCase):
    def test_install_button(self):
        self.assertEqual(M.install_argv("/home/u/a b.rpm"), [str(DEV), "add", "--progress", "/home/u/a b.rpm"])

    def test_system_button(self):
        self.assertEqual(M.system_argv("/home/u/a b.rpm"), [str(DEV), "system-add", "/home/u/a b.rpm"])

    def test_the_file_stays_one_argument_and_no_shell_is_used(self):
        self.assertNotIn("shell=True", SCRIPT.read_text())
        self.assertEqual(len(M.install_argv("/x/$(touch y);.rpm")), 4)


class OutcomeTest(unittest.TestCase):
    def test_install_exit_codes(self):
        self.assertEqual([M.install_outcome(c) for c in (0, 1, 143, 2, 127)],
                         ["done", "failed", "stopped", "failed", "failed"])

    def test_system_exit_codes(self):
        self.assertEqual([M.system_outcome(c) for c in (0, 3, 1, 143)], ["added", "denied", "failed", "failed"])

    def test_progress_lines(self):
        self.assertEqual(M.parse_progress("progress: packages Adding packages to the developer container"),
                         "Adding packages to the developer container")
        self.assertEqual(M.parse_progress("progress: done Developer container is ready"),
                         "Developer container is ready")
        for line in ("Installing: htop", "progress:", "progress: done", "progress: done   ", "", "x progress: a b"):
            self.assertIsNone(M.parse_progress(line), line)

    def test_real_progress_lines_from_nizho_dev_parse(self):
        for key in ("image", "packages", "export", "done"):
            self.assertEqual(M.parse_progress(f"progress: {key} {DEV_MODULE.TEXT[key]}"), DEV_MODULE.TEXT[key])


class WordsTest(unittest.TestCase):
    def test_the_system_warning_is_nizho_dev_s_own(self):
        self.assertEqual(M.system_warning("htop"), DEV_MODULE.TEXT["system_warning"].format(names="htop"))
        self.assertEqual(M.system_warning("htop"),
                         "Adds htop to Nizho's system image. Updates then run through rpm-ostree and need a restart "
                         "to apply. A package that conflicts with a future Nizho update can stop updates until it is "
                         "removed (nizho-dev system-remove).")
        self.assertNotIn("Updates then run through rpm-ostree", SCRIPT.read_text())

    def test_the_container_sentence_says_it_is_not_a_sandbox(self):
        body = M.TEXT["ask_body"]
        self.assertIn("it is not a sandbox", body)
        self.assertIn("Nizho doesn't check who made this file.", body)

    def test_stopped_and_denied_texts(self):
        self.assertEqual(M.TEXT["stopped_body"], "Stopped. Some of it may already be in the container; "
                                                 "installing again finishes it.")
        self.assertEqual(M.TEXT["system_denied"], "Not added: permission was not given.")
        self.assertEqual(M.TEXT["system_done_body"], "Added to the system image. Restart the computer to use it.")
        self.assertEqual(M.TEXT["missing"]["heading"], "This file can't be found")
        self.assertEqual(M.TEXT["invalid"]["heading"], "This file isn't a package that can be installed")

    def test_no_word_the_project_avoids(self):
        text = " ".join(str(v) for v in M.TEXT.values()).lower()
        for word in ("secure", "safe", "verified", "isolated"):
            self.assertNotIn(word, text)


class ProgramTest(unittest.TestCase):
    def test_wrong_arguments_exit_two(self):
        for args in ([], ["a", "b"]):
            result = subprocess.run([sys.executable, "-I", str(SCRIPT), *args], capture_output=True, text=True)
            self.assertEqual(result.returncode, 2, args)

    def test_the_desktop_file(self):
        text = DESKTOP.read_text()
        for line in ("Exec=/usr/libexec/nizho-open-rpm %f", "NoDisplay=true", "Terminal=false",
                     "MimeType=application/x-rpm;"):
            self.assertIn(line, text.splitlines())

    def test_the_containerfile_wires_it_up(self):
        text = (ROOT / "Containerfile").read_text()
        self.assertIn("COPY system/nizho-open-rpm /usr/libexec/nizho-open-rpm", text)
        self.assertIn("application/x-rpm=org.nizho.rpm.desktop", text)
        self.assertIn("/usr/libexec/nizho-open-rpm", text.split("chmod 755", 1)[1])


if __name__ == "__main__":
    unittest.main()
