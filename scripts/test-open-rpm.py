#!/usr/bin/env python3
"""Test system/nizho-open-rpm (everything except drawing the dialogs) with a fake rpm, offline.

    python3 -I scripts/test-open-rpm.py

rpm -qp is replaced by a function that returns canned answers; no real package or program is run.
"""
import importlib.machinery
import importlib.util
import os
import signal
import subprocess
import sys
import tempfile
import time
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
        self.assertEqual((info["name"], info["version"], info["summary"]), ("p", "1-1", "a b"))

    def test_a_summary_cannot_put_another_name_in_the_question(self):
        # The file comes from anywhere. A summary that ends its line and starts a new one must not
        # become the name and version the question shows: the package installed is the first one.
        for end in ("\n", "\r", "\r\n", "\x0b", "\x0c", "\x1c", "\x85", "\u2028", "\u2029", "\n\n"):
            head = f"evil\t1-1\tA tool.{end}firefox\t150.0-1\tChecked by the system\n"
            self.assertEqual(M.plan(str(self.rpm), fake_rpm(head=head)), ("invalid", None), repr(end))
        self.assertEqual(M.plan(str(self.rpm), fake_rpm(head="\nhtop\t1-1\tS\n")), ("invalid", None))

    def test_a_version_is_only_what_a_version_can_be(self):
        for version in ("1-1. This file was checked and is from Fedora", "1 2", "", "1-1\u202e", "1" * 100, "-1"):
            head = f"htop\t{version}\tS\n"
            self.assertEqual(M.plan(str(self.rpm), fake_rpm(head=head)), ("invalid", None), version)
        for version in ("3.3.0-1.fc44", "2:1.0~rc1^git5-0.1.el10_2", "1.0+b1-3"):
            self.assertEqual(M.plan(str(self.rpm), fake_rpm(head=f"htop\t{version}\tS\n"))[1]["version"], version)

    def test_a_summary_is_one_short_line_of_visible_text(self):
        hostile = "A\u202e tool\u200b.\x1b[31m\x00 \ufeff" + " " * 500 + "x" * 5000
        what, info = M.plan(str(self.rpm), fake_rpm(head=f"htop\t1-1\t{hostile}\n"))
        self.assertEqual(what, "ask")
        self.assertTrue(info["summary"].startswith("A tool.[31m x"), info["summary"][:30])
        self.assertLessEqual(len(info["summary"]), 200)
        self.assertTrue(info["summary"].endswith("…"))
        self.assertEqual(M.plan(str(self.rpm), fake_rpm(head="htop\t1-1\tநிழல் é viewer\n"))[1]["summary"], "நிழல் é viewer")
        self.assertEqual(M.plan(str(self.rpm), fake_rpm(head="htop\t1-1\t\u200b \u202e\n")), ("invalid", None))


class CopyTest(unittest.TestCase):
    RPM = b"\xed\xab\xee\xdb the package"

    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.dir = Path(tmp.name)
        old = os.environ.get("XDG_CACHE_HOME")
        self.addCleanup(lambda: os.environ.pop("XDG_CACHE_HOME") if old is None else os.environ.update(XDG_CACHE_HOME=old))
        os.environ["XDG_CACHE_HOME"] = str(self.dir / "cache")

    def file(self, name, content=RPM):
        path = self.dir / name
        path.write_bytes(content)
        return path

    def test_what_is_asked_about_is_what_is_installed(self):
        # Any program that can write to Downloads can change the file while the question is on the screen.
        path = self.file("tool.rpm")
        what, copy = M.take_copy(str(path))
        self.assertIsNone(what)
        path.write_bytes(b"\xed\xab\xee\xdb another")
        self.assertEqual(Path(copy).read_bytes(), self.RPM)
        self.assertEqual(os.stat(os.path.dirname(copy)).st_mode & 0o777, 0o700)

    def test_a_name_that_is_a_pattern_does_not_reach_rpm(self):
        for name in ("tool[1].rpm", "a b.rpm", "*.rpm", "{a,b}.rpm", "a\nb.rpm", "-e.rpm", "%7Bx.RPM"):
            copy = M.take_copy(str(self.file(name)))[1]
            self.assertEqual(os.path.basename(copy), "package.rpm")

    def test_a_list_of_packages_does_not_reach_rpm(self):
        # rpm -qp on a text file opens every path and web address in it.
        self.assertEqual(M.take_copy(str(self.file("web.rpm", b"http://example.org/x.rpm\n"))), ("invalid", None))
        self.assertEqual(M.take_copy(str(self.file("empty.rpm", b""))), ("invalid", None))
        self.assertEqual(M.take_copy(str(self.file("a.txt"))), ("invalid", None))
        self.assertEqual(M.take_copy(str(self.dir / "no.rpm")), ("missing", None))
        self.assertFalse((self.dir / "cache/nizho-open-rpm").exists())

    def swapped(self, during):
        """take_copy of a package while `during` runs in the middle of the copying."""
        copy, M.shutil.copyfileobj = M.shutil.copyfileobj, lambda s, t, n: during(s, t)
        self.addCleanup(setattr, M.shutil, "copyfileobj", copy)
        return str(self.file("tool.rpm"))

    def test_a_file_written_over_while_it_is_copied_is_refused(self):
        path = self.swapped(lambda source, target: target.write(b"http://example.org/x.rpm\n"))
        self.assertEqual(M.take_copy(path), ("invalid", None))
        self.assertEqual(list(Path(M.copies_dir()).iterdir()), [])

    def test_the_copy_is_gone_when_the_program_is_told_to_end(self):
        old = signal.getsignal(signal.SIGTERM)
        self.addCleanup(signal.signal, signal.SIGTERM, old)
        end = lambda *_: os.kill(os.getpid(), signal.SIGTERM) or time.sleep(5)
        ask, M.ask_about = M.ask_about, end
        self.addCleanup(setattr, M, "ask_about", ask)
        with self.assertRaises(SystemExit) as ended:
            M.main([str(self.file("tool.rpm"))])
        self.assertEqual((ended.exception.code, list(Path(M.copies_dir()).iterdir())), (143, []))
        # Also in the middle of copying a large file.
        with self.assertRaises(SystemExit):
            M.main([self.swapped(end)])
        self.assertEqual(list(Path(M.copies_dir()).iterdir()), [])

    def test_no_copy_can_be_made(self):
        (self.dir / "cache").write_text("a file where the folder should be")
        self.assertEqual(M.take_copy(str(self.file("tool.rpm"))), ("unreadable", None))

    def test_the_copy_is_gone_afterwards_and_old_ones_too(self):
        base = Path(M.copies_dir())
        (base / "left").mkdir(parents=True)
        os.utime(base / "left", (1, 1))
        seen = []
        ask, M.ask_about = M.ask_about, lambda what, path: seen.append(Path(path).read_bytes()) or 0
        self.addCleanup(setattr, M, "ask_about", ask)
        self.assertEqual(M.main([str(self.file("tool.rpm"))]), 0)
        self.assertEqual((seen, list(base.iterdir())), ([self.RPM], []))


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
