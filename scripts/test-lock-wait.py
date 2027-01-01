#!/usr/bin/env python3
"""The lock screen's wait after five wrong passwords (desktop/lockscreen/pam_nizho_lock_wait.c), through real libpam.

    python3 -I scripts/test-lock-wait.py

Builds the module with short seconds and asks libpam for the service "kde" from a folder of its own, with the lines the
image gets. A small stand-in knows one password. No password of this computer is asked for and /etc/pam.d is not read.
Each check runs in a process of its own, like kscreenlocker_worker, and is told of the pause after a wrong password as it is.
"""
import ctypes
import os
import re
import signal
import subprocess
import sys
import tempfile
import time
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
LOCK = ROOT / "desktop" / "lockscreen"
SECOND = 0.015                      # how long a second of the wait is here
STANDIN = r'''
#include <security/pam_ext.h>
#include <security/pam_modules.h>
#include <string.h>
int pam_sm_authenticate(pam_handle_t *p, int f, int c, const char **v) {
    const char *typed = NULL; (void)f, (void)c, (void)v;
    if (pam_get_authtok(p, PAM_AUTHTOK, &typed, NULL) != PAM_SUCCESS || !typed) return PAM_AUTH_ERR;
    return strcmp(typed, "right") ? PAM_AUTH_ERR : PAM_SUCCESS;
}
int pam_sm_setcred(pam_handle_t *p, int f, int c, const char **v) { (void)p, (void)f, (void)c, (void)v; return PAM_SUCCESS; }
'''


def worker(folder, service, answers):
    """What kscreenlocker_worker does, with one try for each answer. "-" is a question that was called off."""
    pam = ctypes.CDLL("libpam.so.0")
    libc = ctypes.CDLL(None)
    libc.calloc.restype = libc.strdup.restype = ctypes.c_void_p

    class Message(ctypes.Structure):
        _fields_ = [("style", ctypes.c_int), ("text", ctypes.c_char_p)]

    class Response(ctypes.Structure):
        _fields_ = [("text", ctypes.c_void_p), ("code", ctypes.c_int)]

    Talk = ctypes.CFUNCTYPE(ctypes.c_int, ctypes.c_int, ctypes.POINTER(ctypes.POINTER(Message)), ctypes.POINTER(ctypes.POINTER(Response)), ctypes.c_void_p)

    class Conv(ctypes.Structure):
        _fields_ = [("talk", Talk), ("data", ctypes.c_void_p)]

    def say(*words):
        print(f"{time.monotonic():.3f}", *words, flush=True)

    left = list(answers)

    @Talk
    def talk(count, messages, responses, _data):
        given = ctypes.cast(libc.calloc(count, ctypes.sizeof(Response)), ctypes.POINTER(Response))
        responses[0] = given
        for i in range(count):
            m = messages[i].contents
            if m.style != 1:                            # not a question for a password
                say("INFO", m.text.decode())
                continue
            say("ASK")
            if left[0] == "wait":
                time.sleep(60)
            given[i].text = libc.strdup(b"" if left[0] == "-" else left[0].encode())
        return 0

    @ctypes.CFUNCTYPE(None, ctypes.c_int, ctypes.c_uint, ctypes.c_void_p)
    def pause(result, usec, _data):
        say("PAUSE", result, usec)
        if result:
            time.sleep(usec / 1e6)

    handle, conv = ctypes.c_void_p(), Conv(talk, None)
    pam.pam_start_confdir(service.encode(), b"tester", ctypes.byref(conv), folder.encode(), ctypes.byref(handle))
    if not os.environ.get("NO_PAUSE"):
        pam.pam_set_item(handle, 10, pause)             # PAM_FAIL_DELAY
    while left:
        if left[0].startswith("service="):              # the same handle goes on with another service
            pam.pam_set_item(handle, 1, left.pop(0)[8:].encode())
            continue
        done = pam.pam_authenticate(handle, 0)
        say("RIGHT" if done == 0 else "WRONG")
        left.pop(0)


def setUpModule():
    global TMP
    TMP = tempfile.TemporaryDirectory(prefix="nizho-lock-wait-")
    top = Path(TMP.name)
    (top / "standin.c").write_text(STANDIN)
    done = [subprocess.run(["sh", LOCK / "build.sh", top / f"{name}.so", f"-DSECOND={ns}LL"], capture_output=True, text=True)
            for name, ns in (("wait", int(SECOND * 1e9)), ("fast", 100_000))]
    done.append(subprocess.run(["gcc", "-fPIC", "-shared", "-o", top / "standin.so", top / "standin.c", "-lpam"], capture_output=True, text=True))
    if any(d.returncode for d in done):
        why = "".join(d.stderr for d in done)
        if os.environ.get("CI") or "warning" in why:
            raise RuntimeError(why)
        raise unittest.SkipTest("gcc or pam-devel is not here: " + why[-200:])


def tearDownModule():
    TMP.cleanup()


class Wait(unittest.TestCase):
    def setUp(self):
        self.dir = Path(self.enterContext(tempfile.TemporaryDirectory(prefix="nizho-lock-wait-")))
        self.run_dir = self.dir / "run"
        self.run_dir.mkdir(mode=0o700)
        self.file = self.run_dir / "nizho-lock-wait"
        self.services()

    def services(self, module="wait"):
        """Fedora's file for the lock screen with our lines, and another service that asks the same password check."""
        patch = {"__name__": "patch"}
        exec((LOCK / "nizho-lockscreen-patch.py").read_text(), patch)
        conf = self.dir / "pam.d"
        conf.mkdir(exist_ok=True)
        (conf / "kde").write_text(patch["WAIT"].replace("pam_nizho_lock_wait.so", f"{TMP.name}/{module}.so"))
        (conf / "sudo").write_text(patch["PASSWORD"])
        (conf / "password-auth").write_text(f"auth required pam_faildelay.so delay={int(SECOND * 2e6)}\nauth sufficient {TMP.name}/standin.so\nauth required pam_deny.so\n")

    def start(self, *answers, service="kde", **more):
        return subprocess.Popen([sys.executable, "-I", __file__, "--worker", str(self.dir / "pam.d"), service, *answers],
                                stdout=subprocess.PIPE, text=True, env={"PATH": "/usr/bin", "XDG_RUNTIME_DIR": str(self.run_dir), **more})

    def tries(self, *answers, **more):
        """[(seconds left, ...) before the question, result] for each answer."""
        done = self.start(*answers, **more)
        out, _ = done.communicate(timeout=120)
        self.assertEqual(done.returncode, 0)
        self.said = [line.split(" ", 1) for line in out.splitlines()]
        rounds, times = [], []
        for _, what in self.said:
            if found := re.search(r"in (\d+) second", what):
                times.append(int(found[1]))
            elif what in ("RIGHT", "WRONG"):
                rounds.append((times, what))
                times = []
        self.assertEqual(len(rounds), len(answers))
        return rounds

    def about(self, times, whole):
        """The wait began at this number. On a busy computer the first few are missed: a second is 15 ms here."""
        self.assertTrue(times and whole - 10 <= times[0] <= whole, f"{times[:1]}, not {whole}")

    def test_four_wrong_ones_and_then_the_waits(self):
        got = self.tries(*["bad"] * 10)
        self.assertEqual([t for t, _ in got[:5]], [[]] * 5)
        for (times, _), whole in zip(got[5:], (30, 60, 120, 300, 300), strict=True):
            self.about(times, whole)
            # Every second is told once, in order. A busy computer may skip some, never go back.
            self.assertEqual(times, sorted(set(times), reverse=True))
            self.assertGreater(len(times), whole // 4)
        # The question comes only when the time is over.
        fifth = [float(t) for t, what in self.said if what.startswith("PAUSE ")][4]
        ask = next(float(t) for t, what in self.said if what == "ASK" and float(t) > fifth)
        self.assertGreaterEqual(ask - fifth, 32 * SECOND)
        self.assertLess(ask - fifth, 32 * SECOND + 1)

    def test_the_words_are_the_ones_the_screen_reads(self):
        self.tries(*["bad"] * 6)
        said = [what[5:] for _, what in self.said if what.startswith("INFO ")]
        screen = (LOCK / "NizhoWait.qml").read_text()
        time_left = re.compile(re.search(r"= /(\^.*\$)/\.exec", screen)[1])
        self.assertEqual(said[-1], "You can type your password again.")
        self.assertIn(f'message !== "{said[-1]}"', screen)
        self.assertTrue(all(time_left.fullmatch(line) for line in said[:-1]), said)
        self.assertIn("Too many tries. Try again in 1 second.", said)

    def test_the_right_password_sets_it_back(self):
        got = self.tries("bad", "bad", "bad", "bad", "right", "bad", "bad", "bad", "bad", "right")
        self.assertEqual([t for t, _ in got], [[]] * 10)
        got = self.tries(*["bad"] * 5, "right", "bad", "bad")
        self.assertEqual([r for _, r in got[4:]], ["WRONG", "RIGHT", "WRONG", "WRONG"])
        self.about(got[5][0], 30)
        self.assertEqual((got[6][0], got[7][0]), ([], []))

    def test_the_right_password_as_the_fifth(self):
        got = self.tries(*["bad"] * 4, "right", "bad")
        self.assertEqual([t for t, _ in got], [[]] * 6)

    def test_an_empty_enter_and_a_question_called_off_do_not_count(self):
        got = self.tries(*["", "-"] * 10, "bad", "bad", "bad", "bad", "", "-", "right")
        self.assertEqual({tuple(t) for t, _ in got}, {()})
        for _ in range(8):                              # the greeter ends the process while the question is open
            p = self.start("wait")
            while "ASK" not in p.stdout.readline():
                pass
            p.send_signal(signal.SIGTERM)
            p.communicate()
        self.assertEqual(self.tries("bad", "bad"), [([], "WRONG")] * 2)

    def test_ending_the_process_does_not_end_the_wait(self):
        self.tries(*["bad"] * 8)                        # the next wait: 300
        left = []
        for _ in range(6):
            p = self.start("right")
            left.append(p.stdout.readline())
            p.kill()
            p.communicate()
        left = [int(re.search(r"in (\d+) second", line)[1]) for line in left]
        self.assertEqual(left, sorted(left, reverse=True))
        self.assertLess(left[-1], left[0])
        self.assertEqual(self.tries("right")[0][1], "RIGHT")

    def test_a_hundred_wrong_ones_and_then_the_right_one(self):
        self.services("fast")
        got = self.tries(*["bad"] * 100)
        self.assertEqual([r for _, r in got], ["WRONG"] * 100)
        # Never more than five minutes, and it does not begin anew: as after the eighth.
        self.assertLessEqual(max(max(t, default=0) for t, _ in got), 300)
        self.assertGreater(max(max(t, default=0) for t, _ in got[90:]), 200)
        self.assertEqual(int.from_bytes(self.file.read_bytes()[:8], "little"), 8)
        self.assertEqual([r for _, r in self.tries("right", "right")], ["RIGHT"] * 2)
        self.assertEqual(self.file.read_bytes(), bytes(16))

    def test_a_damaged_file_never_keeps_the_person_out(self):
        big = (2 ** 63 - 1).to_bytes(8, "little")
        for data in (b"", b"x", b"\xff" * 16, b"\0" * 16, big + big, (5).to_bytes(8, "little") + big, big + b"\0" * 8, os.urandom(5000)):
            with self.subTest(data=data[:16]):
                self.file.write_bytes(data)
                begin = time.monotonic()
                self.assertEqual(self.tries("right")[0][1], "RIGHT")
                self.assertLess(time.monotonic() - begin, 310 * SECOND + 2)
                self.assertEqual(self.tries("bad"), [([], "WRONG")])

    def test_a_link_or_a_folder_in_its_place_is_not_used(self):
        other = self.dir / "other"
        other.write_text("mine")
        for make in (lambda: self.file.symlink_to(other), self.file.mkdir, lambda: os.mkfifo(self.file)):
            make()
            got = self.tries(*["bad"] * 6, "right")
            self.assertEqual(got[-1][1], "RIGHT")
            self.assertEqual(other.read_text(), "mine")
            self.file.rmdir() if self.file.is_dir() and not self.file.is_symlink() else self.file.unlink()
        got = self.tries(*["bad"] * 6, "right", XDG_RUNTIME_DIR="/nowhere")
        self.assertEqual(got[-1], ([], "RIGHT"))

    def test_the_pause_is_even_and_the_lock_screen_is_told(self):
        """Less than two seconds between two refusals, four times running, and Plasma never asks for the password again."""
        self.tries(*["bad", "", "right"] * 4, "bad")
        told = [what.split()[1:] for _, what in self.said if what.startswith("PAUSE ")]
        self.assertEqual(len(told), 13)
        for i, (result, usec) in enumerate(told):
            self.assertEqual(result == "0", i % 3 == 2)
            if result != "0":
                self.assertEqual(int(usec), round(SECOND * 2.1e6))

    def test_a_lock_screen_that_does_not_want_the_pause_still_gets_one(self):
        got = self.tries(*["bad"] * 6, "right", "bad", NO_PAUSE="1")
        self.assertEqual([t for t, _ in got[:5] + got[7:]], [[]] * 6)
        self.about(got[5][0], 30)
        self.about(got[6][0], 60)
        ends = [float(t) for t, what in self.said if what == "WRONG"]
        self.assertTrue(all(b - a >= 2 * SECOND for a, b in zip(ends[:4], ends[1:5])))

    def test_the_module_stays_loaded_while_libpam_may_call_it(self):
        """libpam unloads the modules of a service when the program asks another one, and keeps the function for the pause."""
        p = self.start("bad", "service=sudo", "bad", "right")
        out, _ = p.communicate(timeout=60)
        self.assertEqual(p.returncode, 0)
        self.assertEqual(re.findall("RIGHT|WRONG|PAUSE", out), ["PAUSE", "WRONG", "PAUSE", "WRONG", "PAUSE", "RIGHT"])

    def test_only_the_person_may_read_the_count(self):
        self.tries("bad")
        self.assertEqual(self.file.stat().st_mode & 0o777, 0o600)

    def test_a_missing_module_does_not_keep_the_person_out(self):
        self.services("not-there")
        self.assertEqual([r for _, r in self.tries("bad", "right")], ["WRONG", "RIGHT"])

    def test_other_services_neither_wait_nor_count(self):
        self.tries(*["bad"] * 8)                        # the lock screen waits five minutes now
        self.assertEqual(self.tries("bad", "right", service="sudo"), [([], "WRONG"), ([], "RIGHT")])
        self.file.unlink()
        self.tries(*["bad"] * 8, service="sudo")
        self.assertFalse(self.file.exists())

    def test_the_clock_counts_sleep_and_cannot_be_set(self):
        self.tries(*["bad"] * 5)
        until = int.from_bytes(self.file.read_bytes()[8:16], "little") / 1e9
        self.assertAlmostEqual(until - time.clock_gettime(time.CLOCK_BOOTTIME), 30 * SECOND, delta=2)
        uses = subprocess.run(["nm", "-D", "--undefined-only", f"{TMP.name}/wait.so"], capture_output=True, text=True, check=True).stdout
        self.assertEqual(set(re.findall(r"\b\w*(?:time|sleep)\w*\b", uses)), {"clock_gettime", "clock_nanosleep", "sleep", "usleep"})
        code = (LOCK / "pam_nizho_lock_wait.c").read_text()
        self.assertEqual(set(re.findall(r"clock_\w+\((\w+)", code)), {"CLOCK_BOOTTIME"})


if __name__ == "__main__":
    if sys.argv[1:2] == ["--worker"]:
        worker(sys.argv[2], sys.argv[3], sys.argv[4:])
    else:
        unittest.main()
