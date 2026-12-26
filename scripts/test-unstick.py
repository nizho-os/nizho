#!/usr/bin/env python3
"""Check nizho-unstick, offline, with pretend programs.

    python3 -I scripts/test-unstick.py

A pretend browser starts a child whose command line says --type=gpu-process. nizho-unstick must end that child
when the browser sleeps, and must not touch it when the browser is busy, when there is no such child, or when
it already helped twice.
"""
import importlib.machinery
import importlib.util
import json
import os
import signal
import subprocess
import sys
import tempfile
import time
import unittest
from pathlib import Path

HERE = Path(__file__).resolve().parent.parent
HELPER = HERE / "desktop/kwin-scripts/nizho-unstick-helper"
SCRIPT = HERE / "desktop/kwin-scripts/nizho-unstick"
CHILD = "import time; time.sleep(60)"


class Unstick(unittest.TestCase):
    def setUp(self):
        self.run_dir = tempfile.TemporaryDirectory()
        self.programs = []

    def tearDown(self):
        for p in self.programs:
            os.killpg(p.pid, signal.SIGKILL)
            p.wait()
            p.stdout.close()
        self.run_dir.cleanup()

    def program(self, child_args=("--type=gpu-process",), then="time.sleep(60)"):
        code = (f"import subprocess, sys, time\nc = subprocess.Popen([sys.executable, '-c', {CHILD!r}, *{list(child_args)!r}])\n"
                f"print(c.pid, flush=True)\n{then}")
        # through stdin: a real browser's own command line does not name its children's types
        p = subprocess.Popen([sys.executable, "-"], stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True,
                             start_new_session=True)
        p.stdin.write(code)
        p.stdin.close()
        self.programs.append(p)
        return p.pid, int(p.stdout.readline())

    def help(self, pid):
        return subprocess.run([sys.executable, "-I", HELPER, str(pid)], env={**os.environ, "XDG_RUNTIME_DIR": self.run_dir.name},
                              capture_output=True, text=True, check=True).stdout

    @staticmethod
    def ended(pid):
        time.sleep(0.2)
        try:
            return Path(f"/proc/{pid}/stat").read_text().rpartition(")")[2].split()[0] == "Z"
        except FileNotFoundError:
            return True

    def test_stuck_graphics_process_is_ended(self):
        browser, child = self.program()
        self.assertIn("ending its graphics process", self.help(browser))
        self.assertTrue(self.ended(child))
        self.assertFalse(self.ended(browser))

    def test_stopped_graphics_process_is_ended(self):
        browser, child = self.program()
        os.kill(child, signal.SIGSTOP)
        self.help(browser)
        self.assertTrue(self.ended(child))

    def test_busy_browser_is_left_alone(self):
        browser, child = self.program(then="while True: pass")
        self.assertIn("busy", self.help(browser))
        self.assertFalse(self.ended(child))

    def test_other_programs_are_left_alone(self):
        program, child = self.program(child_args=("--type=renderer",))
        self.assertIn("no separate graphics process", self.help(program))
        self.assertFalse(self.ended(child))

    def nested(self, name=sys.executable):
        """A program that starts NAME, which starts a graphics process."""
        inner = (f"import subprocess, sys, time; c = subprocess.Popen([{sys.executable!r}, '-c', {CHILD!r}, '--ty' + 'pe=gpu-process']); "
                 "print(c.pid, flush=True); time.sleep(60)")
        p = subprocess.Popen([sys.executable, "-"], stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True, start_new_session=True)
        p.stdin.write(f"import subprocess, time\nc = subprocess.Popen([{name!r}, '-c', {inner!r}], executable={sys.executable!r})\n"
                      "print(c.pid, flush=True)\ntime.sleep(60)")
        p.stdin.close()
        self.programs.append(p)
        return p.pid, int(p.stdout.readline()), int(p.stdout.readline())

    def test_browser_started_by_a_stuck_program_is_left_alone(self):
        program, _, graphics = self.nested()
        self.assertIn("no separate graphics process", self.help(program))
        self.assertFalse(self.ended(graphics))

    def test_flatpak_sandbox_helper_between_the_two_is_fine(self):
        browser, helper, graphics = self.nested("zypak-sandbox")
        self.assertEqual(self.found_in_flatpak(browser, helper, graphics), [graphics])

    def test_other_program_in_the_same_flatpak_is_left_alone(self):
        stuck, other, graphics = self.nested("other-electron-app")
        self.assertEqual(self.found_in_flatpak(stuck, other, graphics), [])

    def test_another_browser_is_left_alone(self):
        one, _ = self.program()
        _, other_child = self.program()
        self.help(one)
        self.assertFalse(self.ended(other_child))

    def found_in_flatpak(self, browser, *others):
        """What the helper would end if all these programs belonged to the same Flatpak app."""
        loader = importlib.machinery.SourceFileLoader("unstick", str(HELPER))
        helper = importlib.util.module_from_spec(importlib.util.spec_from_loader("unstick", loader))
        sys.dont_write_bytecode = True
        loader.exec_module(helper)
        inside = {str(p) for p in (browser, *others)}
        helper.flatpak = lambda pid: "com.example.Browser" if str(pid) in inside else None
        return helper.graphics_processes(browser)

    def test_second_copy_of_the_same_flatpak_is_left_alone(self):
        stuck, _ = self.program(child_args=("--type=renderer",))
        healthy, graphics = self.program()
        self.assertEqual(self.found_in_flatpak(stuck, healthy, graphics), [])

    def test_own_graphics_process_is_found_beside_a_second_copy(self):
        stuck, own = self.program()
        healthy, graphics = self.program()
        self.assertEqual(self.found_in_flatpak(stuck, own, healthy, graphics), [own])

    def test_detached_graphics_process_of_the_only_copy_is_found(self):
        stuck, _ = self.program(child_args=("--type=renderer",))
        graphics = subprocess.Popen([sys.executable, "-c", CHILD, "--type=gpu-process"], stdout=subprocess.PIPE,
                                    start_new_session=True)
        self.programs.append(graphics)
        self.assertEqual(self.found_in_flatpak(stuck, graphics.pid), [graphics.pid])

    def test_stops_after_two_times(self):
        for _ in range(2):
            self.assertIn("ending", self.help(self.program()[0]))
        browser, child = self.program()
        self.assertIn("already helped", self.help(browser))
        self.assertFalse(self.ended(child))

    def test_package(self):
        meta = json.loads((SCRIPT / "metadata.json").read_text())
        self.assertEqual(meta["KPlugin"]["Id"], SCRIPT.name)
        self.assertTrue(meta["KPlugin"]["EnabledByDefault"])
        self.assertTrue((SCRIPT / "contents" / meta["X-Plasma-MainScript"]).is_file())
        self.assertIn(f'"{SCRIPT.name}@"', (SCRIPT / "contents/code/main.js").read_text())


if __name__ == "__main__":
    unittest.main()
