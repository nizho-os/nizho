#!/usr/bin/env python3
"""Check the dock services with a real systemd user manager of their own: quick changes, crashes, the fallback.

    mkdir /sys/fs/cgroup$(cut -d: -f3 /proc/self/cgroup)/dock-test
    NIZHO_TEST_CGROUP=<that folder> python3 -I scripts/test-dock-live.py

The units, nizho-dock-switch, nizho-dock-start and nizho-apply-look are the repository's own, with their paths moved
into a temporary folder. The two docks are stand-ins that write down the settings they start with. The manager has its
own runtime directory, home and bus, so the session of the person who runs this is not touched. Without
NIZHO_TEST_CGROUP (an empty control group the user may write to) the tests are skipped; checks.yml runs
test-dock-switch.py, which has the same cases against a stand-in systemctl.
"""
import os
import re
import shutil
import signal
import subprocess
import sys
import tempfile
import time
import unittest
from pathlib import Path

SRC = Path(__file__).resolve().parent.parent
CGROUP = os.environ.get("NIZHO_TEST_CGROUP")
RIBBON, CLASSIC = "nizho-ribbon-dock.service", "nizho-crystal-dock.service"
ACCENTS = ["green", "teal", "blue", "indigo", "purple", "pink", "red", "orange", "green", "teal"]

# A dock: takes the Ribbon's bus name when it is the Ribbon, writes "<kind> <pid> <place, or hidden> <colour>" and waits.
DOCK = r'''#!/usr/bin/python3 -I
import ctypes, os, re, signal, sys
ctypes.CDLL(None).prctl(4, 0, 0, 0, 0)      # not dumpable: the crashes made here leave no core files
kind, home, run = sys.argv[1], os.environ["HOME"], os.environ["XDG_RUNTIME_DIR"]
def val(path, key):
    try: return (re.findall(rf"^{key}=(.*)$", open(path).read(), re.M) or ["-"])[0]
    except OSError: return "-"
if os.path.exists(f"{run}/broken-{kind}"):
    open(f"{run}/docks", "a").write(f"{kind} broken - -\n"); sys.exit(1)
cd = f"{home}/.config/crystal-dock/KDE/"
place = val(f"{home}/.config/nizho-ribbon-dockrc", "AutoHide") if kind == "ribbon" else val(cd + "panel_1.conf", "position")
open(f"{run}/docks", "a").write(f"{kind} {os.getpid()} {place} {val(cd + 'appearance.conf', 'backgroundColor2D')}\n")
if kind == "ribbon":
    sd = ctypes.CDLL("libsystemd.so.0"); bus = ctypes.c_void_p()
    assert sd.sd_bus_open_user(ctypes.byref(bus)) >= 0
    assert sd.sd_bus_request_name(bus, b"org.nizho.RibbonDock", ctypes.c_uint64(0)) >= 0
while True: signal.pause()
'''
BUS = """<!DOCTYPE busconfig PUBLIC "-//freedesktop//DTD D-Bus Bus Configuration 1.0//EN" "http://www.freedesktop.org/standards/dbus/1.0/busconfig.dtd">
<busconfig><type>session</type><listen>unix:tmpdir=/tmp</listen><policy context="default"><allow send_destination="*" eavesdrop="true"/><allow eavesdrop="true"/><allow own="*"/></policy></busconfig>
"""


@unittest.skipUnless(CGROUP, "set NIZHO_TEST_CGROUP to an empty control group you may write to")
class Live(unittest.TestCase):
    def setUp(self):
        self.failed = []
        r = self.r = Path(tempfile.mkdtemp(prefix="ndock.", dir="/tmp"))
        self.addCleanup(self.stop)
        units, lib, home = r / "units", r / "lib", r / "home"
        for d in (units / "graphical-session.target.wants", units / "plasma-plasmashell.service.wants", lib, r / "bin", home / ".config/crystal-dock"):
            d.mkdir(parents=True)
        for d in ("KDE", "generic"):
            shutil.copytree(SRC / "desktop/crystal-dock", home / ".config/crystal-dock" / d, ignore=lambda _, n: [f for f in n if not f.endswith(".conf")])
        moved = [("/usr/libexec/plasma-changeicons /usr/lib/plasma-changeicons", "/none"), ("/usr/libexec/", f"{lib}/"),
                 ("/usr/bin/nizho-ribbon-dock", f"{lib}/dock ribbon"), ("/usr/bin/crystal-dock", f"{lib}/dock classic"),
                 ("/usr/share/nizho/accents.list", f"{r}/accents.list")]
        shutil.copy(SRC / "nizho-shell/nizho-shell-common/accents.list", r)

        def put(src, dst):
            text = src.read_text()
            for a, b in moved:
                text = text.replace(a, b)
            dst.write_text(text)
            if dst.parent == lib:
                dst.chmod(0o755)
        for f in ("system/nizho-dock-switch", "system/nizho-apply-look", "desktop/crystal-dock/nizho-dock-start"):
            put(SRC / f, lib / Path(f).name)
        for f in (SRC / "desktop/nizho-ribbon-dock").glob("*.service"):
            if f.name != "nizho-dock-spaces.service":      # that one talks to plasmashell
                put(f, units / f.name)
        for u in (RIBBON, CLASSIC):
            by = re.search(r"(?m)^WantedBy=(.+)$", (units / u).read_text())[1]      # as "systemctl --global enable" does
            (units / f"{by}.wants" / u).symlink_to(units / u)
        (lib / "dock").write_text(DOCK)
        # what nizho-apply-look calls besides, so that nothing of the real desktop is asked
        for name, body in (("plasma-apply-colorscheme", ""), ("plasma-apply-desktoptheme", ""), ("plasma-apply-wallpaperimage", ""),
                           ("dbus-send", 'echo "   boolean true nizho-ok"')):
            (r / "bin" / name).write_text(f"#!/bin/sh\n{body}\nexit 0\n")
        (lib / "nizho-wallpaper").write_text("#!/bin/sh\nexit 0\n")
        for f in [lib / "dock", lib / "nizho-wallpaper", *(r / "bin").iterdir()]:
            f.chmod(0o755)
        for t in ("exit", "shutdown", "basic", "default"):
            (units / f"{t}.target").write_text(f"[Unit]\nDescription={t}\n")
        # As in Plasma's session: plasmashell, and beside it services that take their time (a test can hold them back).
        (units / "graphical-session-pre.target").write_text("[Unit]\nStopWhenUnneeded=yes\n")
        (units / "graphical-session.target").write_text("[Unit]\nWants=graphical-session-pre.target plasma-plasmashell.service slow.service\n"
                                                        "After=graphical-session-pre.target plasma-plasmashell.service slow.service\n")
        (units / "slow.service").write_text(f"[Service]\nType=oneshot\nExecStart=/bin/sh -c 'if [ -e {r}/slow ]; then sleep 6; fi'\n")
        (units / "plasma-plasmashell.service").write_text("[Unit]\nPartOf=graphical-session.target\n[Service]\nType=exec\n"
                                                          f"ExecStartPre=/bin/sh -c '! test -e {r}/no-plasmashell'\nExecStart=/bin/sh -c 'test -e {r}/no-bar || touch {r}/nizho-bar-shown.ini; exec sleep infinity'\n")
        (r / "bus.conf").write_text(BUS)
        # Type=dbus needs a bus that this manager started itself
        (units / "dbus.socket").write_text(f"[Socket]\nListenStream={r}/bus\n")
        (units / "dbus.service").write_text(f"[Unit]\nRequires=dbus.socket\n[Service]\nType=notify\nNotifyAccess=main\nSockets=dbus.socket\n"
                                            f"ExecStart=/usr/bin/dbus-daemon --config-file={r}/bus.conf --address=systemd: --nofork --nopidfile --systemd-activation\n")
        (units / "base.target").write_text("[Unit]\nRequires=dbus.socket dbus.service\nAfter=dbus.service\n")
        self.env = dict(HOME=str(home), XDG_RUNTIME_DIR=str(r), PATH=f"{r}/bin:/usr/bin:/bin", LANG="C.UTF-8", USER=os.environ.get("USER", ""),
                        SYSTEMD_UNIT_PATH=str(units), DBUS_SESSION_BUS_ADDRESS=f"unix:path={r}/bus")
        manager = shutil.which("systemd", path="/usr/lib/systemd")
        with open(r / "log", "w") as log:
            self.sd = subprocess.Popen(["/bin/sh", "-c", 'echo $$ > "$1/cgroup.procs" && exec "$2" --user --unit=base.target --log-target=console', "-", CGROUP, manager],
                                       env=self.env, stdout=log, stderr=subprocess.STDOUT)
        self.until(lambda: self.sc("is-active", "base.target") == "active", "the private manager started")
        self.sign_in()

    def stop(self):
        self.sc("stop", "graphical-session.target", RIBBON, CLASSIC)
        self.sc("stop", "base.target", "dbus.socket", "dbus.service")
        self.sd.send_signal(signal.SIGRTMIN + 24)          # systemd's own "exit now", to the manager started above
        try:
            self.sd.wait(10)
        except subprocess.TimeoutExpired:
            self.sd.kill()
            self.sd.wait()
        subprocess.run(["chmod", "-R", "u+rwx", str(self.r)], capture_output=True)
        shutil.rmtree(self.r, ignore_errors=True)

    # ---- helpers
    def sc(self, *args):
        return subprocess.run(["systemctl", "--user", *args], env=self.env, capture_output=True, text=True, timeout=60).stdout.strip()

    def lib(self, name, *args):
        return subprocess.run([str(self.r / "lib" / name), *args], env=self.env, capture_output=True, text=True, timeout=60)

    def switch(self, *args):
        return self.lib("nizho-dock-switch", *args)

    def look(self, *args):
        """What a click on Light, Dark or an accent does."""
        done = self.lib("nizho-apply-look", *args)
        if done.returncode:
            self.failed.append((args, done.stderr))

    def move(self, dock, place):
        """What Settings does (dock.rs, change). The Ribbon has no place to choose; it hides or not."""
        self.switch("position" if dock == "classic" else "hide", dock, place)
        return self.switch("restart", "--wait")

    def until(self, what, name, wait=20):
        end = time.monotonic() + wait
        while not what():
            self.assertLess(time.monotonic(), end, f"not in time: {name}\n" + (self.r / "log").read_text()[-3000:])
            time.sleep(0.05)

    def sign_in(self):
        self.sc("start", "graphical-session.target")
        self.until(lambda: self.running() in ("ribbon", "classic"), "a dock at sign-in")
        self.quiet()

    def sign_out(self):
        self.sc("stop", "graphical-session.target")
        self.until(lambda: self.running() == "none", "no dock after signing out")

    def status(self):
        return dict(l.split("=", 1) for l in self.switch("status").stdout.split())

    def running(self):
        return self.status()["running"]

    def starts(self):
        f = self.r / "docks"
        return [l.split() for l in f.read_text().splitlines()] if f.exists() else []

    def quiet(self):
        """Nothing is starting or waiting any more."""
        def settled():
            out = self.sc("show", RIBBON, CLASSIC, "nizho-dock-restart.service", "nizho-dock-fallback.service", "-p", "ActiveState", "-p", "Job")
            return not re.search(r"Job=\d", out) and "activating" not in out
        for _ in range(2):          # twice: the fallback starts a moment after the last crash
            self.until(settled, "quiet")
            time.sleep(0.3)
        unit = {"ribbon": RIBBON, "classic": CLASSIC}.get(self.running())
        if unit:
            self.until(lambda: self.sc("show", unit, "-p", "MainPID", "--value") in [l[1] for l in self.starts()], "the dock read its settings")

    def crash(self, unit):
        """Ends the dock with a segmentation fault once it runs; False when Classic has taken over instead."""
        fell = self.r / "nizho-dock-fallback-done"
        pid = 0

        def up():
            nonlocal pid
            pid = int(self.sc("show", unit, "-p", "MainPID", "--value") or 0)
            return fell.exists() or (pid > 1 and self.sc("is-active", unit) == "active")
        self.until(up, f"{unit} runs")
        if fell.exists():
            return False
        os.kill(pid, signal.SIGSEGV)
        return True

    def spread(self, calls, seconds):
        """Starts the calls evenly over the time, without waiting for the one before, as clicks do."""
        import threading
        ts = []
        for c in calls:
            t = threading.Thread(target=c)
            t.start()
            ts.append(t)
            time.sleep(seconds / len(calls))
        for t in ts:
            t.join()
        self.quiet()

    def assertDock(self, dock, place=None, colour=None):
        self.assertEqual(self.failed, [])
        st = self.status()
        self.assertEqual((st["running"], st["fallback"]), (dock, "no"), (self.r / "log").read_text()[-3000:])
        last = self.starts()[-1]
        self.assertEqual(last[0], dock)
        if place:
            self.assertEqual(last[2], place)
        if colour:
            self.assertEqual(last[3], colour)

    # ---- signing in
    def sign_in_with(self, mark, dock):
        self.sign_out()
        self.sc("reset-failed")
        (self.r / mark).touch()
        before = len(self.starts())
        p = subprocess.Popen(["systemctl", "--user", "start", "graphical-session.target"], env=self.env, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
        self.until(lambda: len(self.starts()) > before, f"{dock} with {mark}", 4)
        state = self.sc("is-active", "graphical-session.target")
        p.wait(30)
        self.quiet()
        self.assertDock(dock)
        return state

    def test_the_dock_comes_with_the_desktop_not_after_the_whole_session(self):
        for dock in ("classic", "ribbon"):
            self.switch(dock)
            self.assertNotEqual(self.sign_in_with("slow", dock), "active")
            (self.r / "slow").unlink()

    def test_the_dock_comes_with_the_bar(self):
        for dock in ("classic", "ribbon"):
            self.sign_out()
            (self.r / "nizho-bar-shown.ini").unlink(missing_ok=True)
            (self.r / "no-bar").touch()
            self.switch(dock)
            self.sign_out()
            (self.r / "docks").unlink(missing_ok=True)
            self.sc("--no-block", "start", "graphical-session.target")
            self.until(lambda: self.sc("is-active", "plasma-plasmashell.service") == "active", "plasmashell")
            time.sleep(1.5)
            self.assertFalse((self.r / "docks").exists(), f"{dock} was there before the bar")
            (self.r / "nizho-bar-shown.ini").touch()
            self.until(lambda: self.running() == dock, f"{dock} with the bar", 3)
            (self.r / "no-bar").unlink()

    def test_a_bar_that_never_says_so_holds_the_dock_up_once(self):
        self.sign_out()
        (self.r / "nizho-bar-shown.ini").unlink(missing_ok=True)
        (self.r / "no-bar").touch()
        start = time.monotonic()
        self.sign_in()
        self.until(lambda: self.running() == "classic", "the dock without a word from the bar", 12)
        self.assertGreater(time.monotonic() - start, 6)
        start = time.monotonic()
        self.sc("restart", CLASSIC)
        self.assertLess(time.monotonic() - start, 2)

    def test_the_dock_comes_without_plasmashell(self):
        for dock in ("classic", "ribbon"):
            self.switch(dock)
            self.sign_in_with("no-plasmashell", dock)
            (self.r / "no-plasmashell").unlink()

    def test_a_dock_that_hangs_holds_nothing_else_up(self):
        self.switch("ribbon")
        self.sign_out()
        lib = self.r / "lib" / "dock"
        lib.write_text(DOCK.replace("import ctypes", "import time, ctypes").replace("kind, home", "time.sleep(8 if sys.argv[1] == 'ribbon' else 0)\nkind, home", 1))
        began = time.monotonic()
        self.sc("start", "graphical-session.target")
        self.assertLess(time.monotonic() - began, 4)
        self.until(lambda: self.running() == "ribbon", "the Ribbon, late")

    def test_a_new_account(self):
        """First and second sign-in, a Ribbon that fails at its first start, the next sign-in, and Classic chosen for good."""
        self.sign_out()
        home = self.r / "home"
        line = next(l for l in (SRC / "Containerfile").read_text().splitlines() if "/etc/skel/.config/nizho" in l)
        subprocess.run(["sh", "-ec", line.replace("/etc/skel", str(home))], check=True)
        for _ in range(2):
            (self.r / "docks").unlink(missing_ok=True)
            self.sign_in()
            self.assertDock("ribbon")
            self.assertEqual([s[0] for s in self.starts()], ["ribbon"], "Classic was not there first")
            self.sign_out()
        (self.r / "broken-ribbon").touch()
        self.sign_in()
        self.until(lambda: self.running() == "classic", "Classic after the crashes", 20)
        st = self.status()
        self.assertEqual((st["choice"], st["fallback"]), ("ribbon", "yes"))
        self.sign_out()
        (self.r / "broken-ribbon").unlink()
        self.sign_in()
        self.assertEqual(self.running(), "ribbon")
        self.assertEqual(self.switch("classic").returncode, 0)
        for _ in range(2):
            self.sign_out()
            self.sign_in()
            self.assertDock("classic")

    # ---- quick changes
    def test_ten_accents_in_ten_seconds_with_classic(self):
        self.spread([lambda a=a: self.look("dark", a) for a in ACCENTS], 10)
        self.assertDock("classic", colour="#a61c2027")
        self.assertGreater(len(self.starts()), 5, "one restart for each change that is a second apart")

    def test_ten_light_dark_changes_in_ten_seconds_with_classic(self):
        self.spread([lambda i=i: self.look(("dark", "light")[i % 2]) for i in range(10)], 10)
        self.assertDock("classic", colour="#99f6f7f9")

    def test_ten_places_in_ten_seconds_with_classic(self):
        self.spread([lambda i=i: self.move("classic", ("bottom", "left", "right")[i % 3]) for i in range(9)] + [lambda: self.move("classic", "left")], 10)
        self.assertDock("classic", place="2")

    def test_hiding_ten_times_in_ten_seconds_with_the_ribbon(self):
        self.switch("ribbon")
        self.spread([lambda i=i: self.move("ribbon", ("off", "on")[i % 2]) for i in range(10)], 10)
        self.assertDock("ribbon", place="true")

    def test_ten_accents_and_looks_leave_the_ribbon_alone(self):
        self.switch("ribbon")
        before = len(self.starts())
        self.spread([lambda i=i: self.look(("dark", "light")[i % 2], ACCENTS[i]) for i in range(10)], 5)
        self.assertDock("ribbon")
        self.assertEqual(len(self.starts()), before)

    def test_ten_changes_in_one_second_are_one_or_two_restarts(self):
        before = len(self.starts())
        self.spread([lambda i=i: self.move("classic", ("bottom", "left")[i % 2]) if i % 3 else self.look("light", ACCENTS[i]) for i in range(9)]
                    + [lambda: self.move("classic", "right")], 1)
        self.assertDock("classic", place="3", colour="#99f6f7f9")
        self.assertLessEqual(len(self.starts()) - before, 3)

    def test_ten_switches_in_ten_seconds(self):
        self.spread([lambda i=i: self.switch(("ribbon", "classic")[i % 2]) for i in range(10)], 10)
        self.assertDock("classic")
        self.spread([lambda i=i: self.switch(("ribbon", "classic")[i % 2]) for i in range(9)], 9)
        self.assertDock("ribbon")

    # ---- crashes
    def five_crashes(self):
        """Crashes the Ribbon each time it comes up, up to five times; it must be Classic's turn before that."""
        crashes = 0
        for _ in range(5):
            crashes += self.crash(RIBBON)
            time.sleep(0.5)
        self.assertEqual(crashes, 3)
        self.until(lambda: self.running() == "classic", "Classic after the crashes")
        self.quiet()
        self.assertEqual({k: self.status()[k] for k in ("choice", "running", "fallback")}, {"choice": "ribbon", "running": "classic", "fallback": "yes"})

    def test_crashes_in_a_row_bring_classic_back(self):
        self.switch("ribbon")
        self.five_crashes()
        self.assertEqual([s[0] for s in self.starts()], ["classic", "ribbon", "ribbon", "ribbon", "classic"])

    def test_crashes_after_quick_changes_still_count(self):
        self.switch("ribbon")
        self.spread([lambda i=i: self.move("ribbon", ("off", "on")[i % 2]) for i in range(4)], 2)
        self.five_crashes()

    def test_a_ribbon_that_no_longer_starts_leaves_classic_on(self):
        self.switch("ribbon")
        (self.r / "broken-ribbon").touch()
        self.crash(RIBBON)
        self.until(lambda: self.running() == "classic", "Classic")
        self.quiet()
        self.assertEqual(self.status()["fallback"], "yes")

    def test_choosing_classic_after_the_fallback_is_kept(self):
        self.switch("ribbon")
        self.five_crashes()
        before = self.starts()
        self.assertEqual(self.switch("classic").returncode, 0)
        self.quiet()
        self.assertEqual({k: self.status()[k] for k in ("choice", "running", "fallback")}, {"choice": "classic", "running": "classic", "fallback": "no"})
        self.assertEqual(self.starts(), before, "Classic went on running")
        self.sign_out()
        self.sign_in()
        self.assertDock("classic")
        self.assertEqual([s[0] for s in self.starts()[len(before):]], ["classic"], "Ribbon is not tried again")

    def test_signing_in_again_at_once_tries_the_ribbon_again(self):
        self.switch("ribbon")
        self.five_crashes()
        self.sign_out()
        self.assertTrue((self.r / "nizho-dock-fallback-done").exists(), "the runtime directory stayed")
        self.sign_in()
        self.assertEqual((self.status()["choice"], self.running()), ("ribbon", "ribbon"))

    def test_signing_out_and_in_five_times_is_not_a_crash(self):
        self.switch("ribbon")
        for _ in range(5):
            self.sign_out()
            self.sign_in()
        self.assertDock("ribbon")

    def end(self, unit, sig):
        os.kill(int(self.sc("show", unit, "-p", "MainPID", "--value")), sig)

    def test_classic_comes_back_when_it_crashes_or_is_closed(self):
        n = len(self.starts())
        for sig in (signal.SIGSEGV, signal.SIGTERM, signal.SIGKILL):      # SIGTERM: it ended without a fault, as when it is closed
            self.end(CLASSIC, sig)
            n += 1
            self.until(lambda: len(self.starts()) == n, f"Classic after {sig}", 6)
            self.quiet()
            self.assertDock("classic")

    def test_a_classic_that_is_switched_off_or_signed_out_stays_away(self):
        self.switch("ribbon")
        time.sleep(3)
        self.assertDock("ribbon")
        self.switch("classic")
        self.sign_out()
        n = len(self.starts())
        time.sleep(3)
        self.assertEqual((self.running(), len(self.starts())), ("none", n))

    def test_a_classic_that_keeps_ending_stops_and_settings_can_start_it(self):
        (self.r / "broken-classic").touch()
        self.crash(CLASSIC)
        self.until(lambda: self.sc("show", CLASSIC, "-p", "Result", "--value") == "start-limit-hit", "Classic given up", 30)
        self.assertEqual(len(self.starts()), 5)
        (self.r / "broken-classic").unlink()
        self.assertEqual(self.switch("classic").returncode, 0)
        self.assertDock("classic")


if __name__ == "__main__":
    unittest.main(verbosity=2)
