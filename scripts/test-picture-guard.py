#!/usr/bin/env python3
"""When nizho-picture-guard offers basic graphics, with a pretend journal, /sys, /boot and console, offline.

    python3 -I scripts/test-picture-guard.py

The worst it could do is take a working desktop away. So most of these are computers it must leave alone. KWin, GRUB,
systemd and a real text console are not started here: a virtual machine has to show that part.
"""
import importlib.machinery
import importlib.util
import io
import json
import os
import pty
import select
import sys
import tempfile
import threading
import time
import unittest
from contextlib import redirect_stdout
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
sys.dont_write_bytecode = True
loader = importlib.machinery.SourceFileLoader("nizho_picture_guard", str(ROOT / "system/nizho-picture-guard"))
guard = importlib.util.module_from_spec(importlib.util.spec_from_loader("nizho_picture_guard", loader))
loader.exec_module(guard)

INVALID = "Modeset failed: Invalid argument"


def line(at, message=INVALID, pid="1673"):
    return json.dumps({"__MONOTONIC_TIMESTAMP": str(int(at * 1e6)), "_PID": pid, "MESSAGE": message})


def loop(start, seconds, rate=15):
    return [start + i / rate for i in range(int(seconds * rate))]


class Decision(unittest.TestCase):
    def hit(self, lines, start=100.0, end=None):
        """What the watcher decides; its clock is the last line's time, or `end`."""
        clock = [start]

        def feed():
            for text in lines:
                if text:
                    try:
                        clock[0] = int(json.loads(text)["__MONOTONIC_TIMESTAMP"]) / 1e6
                    except (ValueError, KeyError, TypeError):
                        pass
                yield text
            clock[0] = end or clock[0] + 1000
            yield ""
        return guard.watch(feed(), start, now=lambda: clock[0])

    def test_the_dells_endless_loop_is_seen(self):
        # Both sessions of 30 December: 15 a second; the second had a pause of 4.9 s in it. The first ended after 7 s.
        self.assertTrue(self.hit([line(t) for t in loop(110, 15)]))
        self.assertTrue(self.hit([line(t) for t in loop(110, 3) + loop(117.9, 20)]))
        self.assertFalse(self.hit([line(t) for t in loop(110, 6.9)]))

    def test_a_working_computer_is_never_hit(self):
        for what, times in (("nothing", []), ("one refusal", [120]), ("a screen is plugged in", loop(120, 1)), ("a short storm", loop(120, 2, 200)),
                            ("one now and then", [105 + 3 * i for i in range(20)]), ("a storm, then one much later", loop(110, 2, 30) + [150]),
                            ("three storms", loop(110, 1, 30) + loop(130, 1, 30) + loop(150, 1, 30))):
            with self.subTest(what=what):
                self.assertFalse(self.hit([line(t) for t in times]))

    def test_other_lines_do_not_count(self):
        for message in ("Modeset failed: EACCESS", "Modeset failed: Permission denied", "Failed to create framebuffer: Invalid argument", "x " + INVALID, "", None, [1, 2]):
            with self.subTest(message=message):
                self.assertFalse(self.hit([line(t, message) for t in loop(110, 30)]))
        self.assertFalse(self.hit(["{half", "[]", "{}", "7", ""] * 50))

    def test_every_kwin_counts_for_itself_and_only_since_the_sign_in(self):
        self.assertFalse(self.hit([line(t, pid=str(i // 20)) for i, t in enumerate(loop(110, 30))]))
        self.assertFalse(self.hit([line(t) for t in loop(10, 60)]), "before this sign-in")

    def test_it_ends_after_three_minutes(self):
        self.assertFalse(self.hit([line(t) for t in loop(100 + guard.WATCH + 1, 30)]))
        self.assertFalse(self.hit([""] * 5, end=100 + guard.WATCH + 1))


class Computer(unittest.TestCase):
    def setUp(self):
        t = tempfile.TemporaryDirectory()
        self.addCleanup(t.cleanup)
        self.top = Path(t.name)

    def put(self, name, text):
        f = self.top / name
        f.parent.mkdir(parents=True, exist_ok=True)
        f.write_text(text)

    def screens(self, **connectors):
        for name, state in connectors.items():
            self.put(f"class/drm/{name.replace('_', '-')}/status", state + "\n")
        return guard.screens(str(self.top))

    def test_screens_are_counted_over_all_graphics_chips(self):
        self.assertEqual(guard.screens(str(self.top)), 0)
        self.assertEqual(self.screens(card1_eDP_1="connected", card1_DP_1="disconnected", card1_Writeback_1="unknown"), 1)
        self.assertEqual(self.screens(card0_HDMI_A_1="connected"), 2)

    def test_it_is_offered_only_when_the_start_menu_can_do_it(self):
        boot = str(self.top)
        self.assertFalse(guard.basic_offered(boot))
        self.put("grub2/grub.cfg", (ROOT / "desktop/grub-theme-nizho/12_nizho_menu.cfg").read_text())
        self.assertFalse(guard.basic_offered(boot))
        self.put(guard.BASIC, "title x\n")
        self.assertTrue(guard.basic_offered(boot))
        self.put("grub2/grub.cfg", "an older menu\n")
        self.assertFalse(guard.basic_offered(boot))

    def test_a_note_grub_could_not_take_away_is_seen(self):
        for text, want in (("", False), ("boot_success=1\nnizho_next=\n", False), ("nizho_next=basic\nboot_success=1\n####", True)):
            self.put("grub2/grubenv", text)
            self.assertEqual(guard.left(str(self.top)), want)

    def test_the_note_is_written_with_grubs_own_program(self):
        did, run = [], guard.subprocess.run
        self.addCleanup(setattr, guard.subprocess, "run", run)
        guard.subprocess.run = lambda c, **k: did.append(c)
        self.put("grub2/grubenv", "x")
        guard.note(["set", "nizho_next=basic"], str(self.top))
        env = f"{self.top}/grub2/grubenv"
        self.assertEqual(did, [["grub2-editenv", env, "set", "nizho_next=basic"], ["sync", "-f", env]])

        def broken(c, **k):
            raise guard.subprocess.CalledProcessError(1, c)
        guard.subprocess.run = broken
        with redirect_stdout(io.StringIO()) as said:
            guard.note(["set", "nizho_next=basic"], str(self.top))
        self.assertIn("stay as they are", said.getvalue())

    def run_main(self, loops=True, screens=1, offered=True, answer=True, cmdline="rw quiet", left=False):
        did = []
        new = {"left": lambda: left, "read": lambda path: cmdline, "journal": lambda uid: None, "watch": lambda *a: did.append("watched") or loops,
               "screens": lambda: screens, "basic_offered": lambda: offered, "ask": lambda: did.append("asked") or answer, "note": lambda change: did.append(" ".join(change))}
        run = guard.subprocess.run
        for name, f in new.items():
            self.addCleanup(setattr, guard, name, getattr(guard, name))
            setattr(guard, name, f)
        guard.subprocess.run = lambda c, **k: did.append(" ".join(c))
        try:
            with redirect_stdout(io.StringIO()):
                self.assertEqual(guard.main("1000"), 0)
        finally:
            guard.subprocess.run = run
        return did

    def test_it_restarts_only_when_the_person_says_so(self):
        self.assertEqual(self.run_main(), ["watched", "asked", "set nizho_next=basic", "systemctl reboot"])
        self.assertEqual(self.run_main(answer=False), ["watched", "asked"])
        for no in ({"loops": False}, {"screens": 0}, {"screens": 2}, {"offered": False}):
            with self.subTest(no=no):
                self.assertEqual(self.run_main(**no), ["watched"])
        self.assertEqual(self.run_main(cmdline="nomodeset rw", left=True), ["unset nizho_next"], "a start with basic graphics: only tidied up")

    def test_the_question_on_a_console(self):
        for keys, want in ((b"\r", True), (b"\x1b", False), (b"x\x1b[A", False)):
            with self.subTest(keys=keys):
                ours, theirs = pty.openpty()
                calls, got, real = [], [], guard.fcntl.ioctl

                def ioctl(fd, call, arg=0):
                    calls.append((call, arg))
                    return guard.struct.pack("HHH", 2, 0, 0) if call == guard.VT_GETSTATE else 0
                guard.fcntl = type("f", (), {"ioctl": staticmethod(ioctl)})
                try:
                    t = threading.Thread(target=lambda: got.append(guard.ask(os.ttyname(theirs))), daemon=True)
                    t.start()
                    shown = b""
                    end = time.monotonic() + 10
                    while not (b"start menu.\r\n" in shown and any(c == guard.VT_ACTIVATE for c, _ in calls)):
                        self.assertLess(time.monotonic(), end, shown)
                        if select.select([ours], [], [], 0.05)[0]:
                            shown += os.read(ours, 4096)
                    if keys.startswith(b"x"):       # other keys, an arrow key among them, are no answer
                        for k in (b"x", b"\x1b[A"):
                            os.write(ours, k)
                            t.join(0.3)
                            self.assertEqual(got, [])
                        keys = b"\x1b"
                    os.write(ours, keys)
                    t.join(5)
                finally:
                    guard.fcntl = type("f", (), {"ioctl": staticmethod(real)})
                    os.close(ours)
                    os.close(theirs)
                self.assertEqual(got, [want])
                self.assertEqual([a for c, a in calls if c == guard.VT_ACTIVATE], [8] if want else [8, 2], "Esc goes back to where the person was")

    def test_the_words(self):
        self.assertTrue(guard.QUESTION.isascii(), "a text console may have no other letters")
        self.assertLessEqual(max(map(len, guard.QUESTION.splitlines())), 78)
        self.assertNotRegex(guard.QUESTION, r"(?i)secure|protected|safe\b|100 ?%|cannot be|never")

    def test_the_image_has_it_and_starts_it_with_every_sign_in(self):
        image = (ROOT / "Containerfile").read_text()
        for f, to in (("--chmod=755 system/nizho-picture-guard", "/usr/libexec/nizho-picture-guard"),
                      ("system/systemd/nizho-picture-guard@.service", "/usr/lib/systemd/system/nizho-picture-guard@.service"),
                      ("system/systemd/user@.service.d/60-nizho-picture-guard.conf", "/usr/lib/systemd/system/user@.service.d/60-nizho-picture-guard.conf")):
            self.assertIn(f"COPY {f} {to}\n", image)
        self.assertIn("\nWants=nizho-picture-guard@%i.service\n", (ROOT / "system/systemd/user@.service.d/60-nizho-picture-guard.conf").read_text())
        unit = (ROOT / "system/systemd/nizho-picture-guard@.service").read_text()
        for want in ("Type=exec", "ExecStart=/usr/libexec/nizho-picture-guard %i", "PrivateMounts=yes", "PartOf=user@%i.service"):
            self.assertIn(want + "\n", unit)
        # The note has the same name and value on both sides.
        self.assertIn('if [ "$nizho_once" = "basic" ]; then', (ROOT / "desktop/grub-theme-nizho/12_nizho_menu.cfg").read_text())
        self.assertIn('note(["set", "nizho_next=basic"])', (ROOT / "system/nizho-picture-guard").read_text())


if __name__ == "__main__":
    unittest.main()
