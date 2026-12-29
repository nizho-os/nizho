#!/usr/bin/env python3
"""Check nizho-screen-saver: what keeps the saver from showing, what ends it, that the keyboard
goes back to the window that had it, and that a password typed by habit does not reach a window.

Runs on a hidden nested KWin with two screens, a private bus with stand-ins for the lock screen,
PowerDevil and meeting mode (examples/fake_desktop.rs) and a stand-in pw-dump; nothing of the
running session is used. It cannot stand in for the real lock screen, PowerDevil or PipeWire.
Needs what test-screen-saver-overlay.py needs, and cargo when the programs are not given.

Run: python3 scripts/test-screen-saver-gate.py [--view PROGRAM] [--cargo-target FOLDER]
"""

import argparse
import importlib.util
import json
import os
from pathlib import Path
import signal
import subprocess
import sys
import tempfile
import time

sys.dont_write_bytecode = True
ROOT = Path(__file__).resolve().parent.parent
_spec = importlib.util.spec_from_file_location("overlay", ROOT / "scripts" / "test-screen-saver-overlay.py")
overlay = importlib.util.module_from_spec(_spec)
_spec.loader.exec_module(overlay)
frames = overlay.frames

from gi.repository import Gio, GLib

A, B = overlay.SCREENS
PASSWORD = [25, 30, 31, 31, 17, 24, 19, 32, 28]    # the word, and Enter
KEY_A, BTN_LEFT, POINTS = overlay.KEY_A, overlay.BTN_LEFT, overlay.POINTS
# The window underneath, here not full screen: a full-screen one keeps the saver away.
VICTIM = overlay.VICTIM.replace("Window.FullScreen", "Window.Maximized")

# A microphone being recorded from, in the shape pw-dump prints (see nizho-sensors' tests).
MICROPHONE = [
    {"id": 56, "type": "PipeWire:Interface:Node", "info": {"props": {"media.class": "Audio/Source"}}},
    {"id": 84, "type": "PipeWire:Interface:Node",
     "info": {"props": {"media.class": "Stream/Input/Audio", "client.id": 83, "application.name": "call"}}},
    {"id": 83, "type": "PipeWire:Interface:Client", "info": {"props": {"application.name": "call"}}},
    {"id": 77, "type": "PipeWire:Interface:Link",
     "info": {"state": "active", "output-node-id": 56, "input-node-id": 84}},
]

PW_DUMP = """#!/bin/sh
if [ "$1" = --monitor ]; then
    # As pw-dump --monitor: it says something each time the graph changes.
    was=
    while [ -d "$FAKE_DIR" ]; do
        [ -e "$FAKE_DIR/hang-monitor" ] && exec sleep 30
        is=$(cat "$FAKE_DIR/pw.json" 2>/dev/null)
        [ "$is" = "$was" ] || printf '[\\n  {\\n    "id": 77,\\n    "type": "PipeWire:Interface:Link",\\n    "info": {}\\n  }\\n]\\n'
        was=$is
        sleep .05
    done
    exit
fi
echo >> "$FAKE_DIR/../pw-reads"
[ -e "$FAKE_DIR/hang-pw" ] && exec sleep 30
[ -e "$FAKE_DIR/broken-pw" ] && exit 1
cat "$FAKE_DIR/pw.json" 2>/dev/null || echo '[]'
"""


class Gate:
    def __init__(self, hidden, saver, view, fake):
        self.h, self.program = hidden, saver
        work = hidden.work
        self.fake = work / "fake"
        (work / "bin").mkdir()
        self.fake.mkdir()
        (work / "bin" / "pw-dump").write_text(PW_DUMP)
        # Stands where the view is installed: says that it was started, then is the view.
        (work / "bin" / "view").write_text(f'#!/bin/sh\n: > "$FAKE_DIR/view-started"\nexec "{view}" "$@"\n')
        for program in (work / "bin").iterdir():
            program.chmod(0o755)
        hidden.env.update(PATH=f"{work / 'bin'}:{hidden.env['PATH']}", FAKE_DIR=str(self.fake),
                          NIZHO_SAVER_VIEW=str(work / "bin" / "view"), NIZHO_SAVER_ALLOW_SOFTWARE="1",
                          NIZHO_SAVER_SCRIPT=str(frames.SOURCE / "fullscreen.js"))
        hidden.start([fake], "fake.log")
        self.wait_for(lambda: "ready" in (work / "fake.log").read_text(), "the stand-ins")
        (work / "victim.qml").write_text(VICTIM)
        self.windows = {}
        self.runs = 0
        for screen in (A, B):
            self.open(screen)

    @staticmethod
    def wait_for(what, name, seconds=10):
        end = time.monotonic() + seconds
        while time.monotonic() < end:
            if what():
                return True
            time.sleep(.05)
        sys.exit(f"gave up waiting for {name}")

    def open(self, screen):
        log = self.h.work / f"window-{screen}.log"
        process = self.h.start(["qml6", str(self.h.work / "victim.qml")], log.name)
        self.wait_for(lambda: "ready" in log.read_text(), "a window")
        time.sleep(1)
        self.h.place(process.pid, screen, full=False)
        self.windows[screen] = (process, log)

    def close(self, screen):
        process, _ = self.windows.pop(screen)
        process.terminate()
        process.wait(10)
        time.sleep(.5)

    def keys(self, screen):
        return self.windows[screen][1].read_text().count("got key press") if screen in self.windows else 0

    def key(self):
        self.h.input.key(KEY_A, 1)
        time.sleep(.05)
        self.h.input.key(KEY_A, 0)
        time.sleep(.4)

    def typed(self):
        """Which window a key reaches now."""
        before = {s: self.keys(s) for s in self.windows}
        self.key()
        return [s for s in self.windows if self.keys(s) > before[s]]

    def work_on(self, screen, pointer):
        """Type on one screen, with the pointer left resting on `pointer`."""
        self.h.input.warp(*POINTS[screen])
        self.h.input.button(BTN_LEFT, 1)
        self.h.input.button(BTN_LEFT, 0)
        time.sleep(.4)
        self.h.input.warp(*POINTS[pointer])
        time.sleep(.4)

    def events(self):
        """Everything the windows were given so far."""
        return sum(log.read_text().count("got ") for _, log in self.windows.values())

    def type(self, codes, first=lambda: None):
        """Ten keys a second; `first` is called after the first press."""
        for number, code in enumerate(codes):
            self.h.input.key(code, 1)
            if number == 0:
                first()
            time.sleep(.05)
            self.h.input.key(code, 0)
            time.sleep(.05)

    def set(self, name, content=""):
        (self.fake / name).write_text(content)

    def clear(self):
        for item in self.fake.iterdir():
            item.unlink()
        time.sleep(.15)

    def run(self, *args):
        (self.fake / "view-started").unlink(missing_ok=True)
        self.runs += 1
        return self.h.start([self.program, *args], f"run-{self.runs}.log")

    def said(self):
        return (self.h.work / f"run-{self.runs}.log").read_text().strip()

    def shown(self):
        """Starts it and waits until the view has had time to cover the screens."""
        process = self.run()
        self.wait_for(lambda: (self.fake / "view-started").exists() or process.poll() is not None, "the view")
        if process.poll() is not None:
            sys.exit(f"the saver did not show: {process.returncode} {self.said()}")
        time.sleep(1.2)
        return process

    def view_of(self, process):
        children = Path(f"/proc/{process.pid}/task/{process.pid}/children").read_text().split()
        for child in map(int, children):
            if b"--" not in Path(f"/proc/{child}/cmdline").read_bytes().split(b"\0")[0]:
                if "screen-saver-view" in os.readlink(f"/proc/{child}/exe"):
                    return child
        sys.exit("no view process")

    def stop(self, process):
        process.send_signal(signal.SIGTERM)
        return overlay.ended(process)[0]


def typing(g, check):
    """What is typed to end the saver, or goes on after it, stays out of the windows."""
    def stop(process):
        return lambda: process.send_signal(signal.SIGTERM)    # nizho-priority stops the unit on any input

    def back(name, process, before, within, started):
        code, _ = overlay.ended(process, 6)
        took = time.monotonic() - started
        time.sleep(.4)
        leaked, after = g.events() - before, g.typed()
        check(f"{name}: nothing in a window, then the keyboard is back", code == 0 and leaked == 0 and after == [A]
              and took <= within, f"exit {code}, {leaked} events, after {took:.2f} s, then keys go to {after}")

    for name, stopped in (("a password and Enter", False), ("a password and Enter, the unit is stopped meanwhile", True)):
        g.work_on(A, B)
        process, before, started = g.shown(), g.events(), time.monotonic()
        g.type(PASSWORD, stop(process) if stopped else lambda: None)
        back(name, process, before, 2.5, started)

    for name, stopped in (("a key held for 2 s", False), ("a key held for 2 s, the unit is stopped meanwhile", True)):
        g.work_on(A, B)
        process, before, started = g.shown(), g.events(), time.monotonic()
        h = g.h
        h.input.key(KEY_A, 1)
        if stopped:
            stop(process)()
        time.sleep(2)
        h.input.key(KEY_A, 0)
        back(name, process, before, 3.2, started)

    g.work_on(A, B)
    process, started = g.shown(), time.monotonic()
    g.h.input.key(KEY_A, 1)
    code, _ = overlay.ended(process, 6)
    took = time.monotonic() - started
    g.h.input.key(KEY_A, 0)
    time.sleep(.3)
    # Held longer than that it repeats in the window, as any held key does.
    check("a key that never comes up: the hold ends after 3 s", code == 0 and 2.9 <= took <= 3.7, f"{took:.2f} s")

    g.work_on(A, B)
    process, started = g.shown(), time.monotonic()
    while process.poll() is None and time.monotonic() - started < 6:
        g.type([KEY_A])
    took = time.monotonic() - started
    check("typing without a pause: the hold ends after 3 s", 2.9 <= took <= 3.7, f"{took:.2f} s")

    g.work_on(A, B)
    process, started = g.shown(), time.monotonic()
    g.h.input.move(20, 0)
    code, _ = overlay.ended(process, 6)
    took = time.monotonic() - started
    after = g.typed()
    check("the pointer alone gives the keyboard back at once", code == 0 and took < 1 and after == [A],
          f"{took:.2f} s, then keys go to {after}")

    # Whatever ends a program ends its hold.
    def view_dies(process):
        os.kill(g.view_of(process), signal.SIGKILL)
        overlay.ended(process, 5)

    def saver_dies(process):
        process.kill()
        process.wait(5)
        time.sleep(.6)
        g.run("--restore-focus").wait(10)    # what the unit's ExecStopPost does

    def lock(process):
        g.set("about-to-lock")
        _, took = overlay.ended(process, 5)
        check("a lock ends the hold at once", took <= .6, f"{took:.2f} s")

    for name, finish in (("the view dies while it holds", view_dies), ("the saver dies while the view holds", saver_dies),
                         ("a lock", lock), ("a lock after the unit was stopped", lock)):
        g.work_on(A, B)
        process = g.shown()
        g.h.input.key(KEY_A, 1)
        if "stopped" in name:
            stop(process)()
        time.sleep(.8)
        held = process.poll() is None
        finish(process)
        g.h.input.key(KEY_A, 0)
        time.sleep(.5)
        if finish is not lock:
            after = g.typed()
            check(f"{name}: the keyboard is back", held and after == [A], f"held {held}, then keys go to {after}")
        g.clear()


def run(g, check):
    h = g.h

    def refused(name, within=1.5):
        started = time.monotonic()
        process = g.run()
        code, _ = overlay.ended(process, 6)
        took = time.monotonic() - started
        check(f"not shown: {name}", code == 4 and took <= within and not (g.fake / "view-started").exists(),
              f"exit {code} after {took:.2f} s; {g.said().splitlines()[-1] if g.said() else ''}")

    def shows(name):
        process = g.run()
        time.sleep(1.5)
        up = process.poll() is None and (g.fake / "view-started").exists()
        code = g.stop(process) if up else process.returncode
        check(f"shown: {name}", up and code == 0, f"exit {code}; {g.said()[-120:]}")

    g.work_on(A, A)
    shows("nothing in the way")
    for name, file, content, within in (
            ("the screen is locked", "locked", "", 1.5), ("the lock state cannot be read", "error-locked", "", 1.5),
            ("something keeps the screen on", "inhibited", "", 1.5),
            ("PowerDevil does not answer", "hang-inhibited", "", 3),
            ("the microphone is in use", "pw.json", json.dumps(MICROPHONE), 1.5),
            ("pw-dump fails", "broken-pw", "", 1.5), ("pw-dump does not answer", "hang-pw", "", 3),
            ("meeting mode is on", "meeting", "", 1.5), ("Phone Transfer shows a code or sends", "sending", "", 1.5)):
        g.set(file, content)
        time.sleep(.15)
        refused(name, within)
        g.clear()

    g.set("sending-over")
    time.sleep(.15)
    shows("Phone Transfer's window is open and nothing is sent")
    g.clear()

    motion = h.work / "config" / "kdeglobals"
    motion.write_text("[KDE]\nAnimationDurationFactor=0\n")
    refused("Reduce motion is on")
    motion.unlink()

    script = h.env["NIZHO_SAVER_SCRIPT"]
    h.env["NIZHO_SAVER_SCRIPT"] = str(h.work / "no-such.js")
    refused("KWin cannot say whether a window fills the screen", 3)
    h.env["NIZHO_SAVER_SCRIPT"] = script

    def window_script(body):
        path = h.work / "window.js"
        path.write_text("for (const w of workspace.windowList()) if (w.pid === %d) { %s }"
                        % (g.windows[B][0].pid, body))
        bus = h.connect()
        for method, args in (("unloadScript", GLib.Variant("(s)", ("window",))),
                             ("loadScript", GLib.Variant("(ss)", (str(path), "window"))), ("start", None)):
            bus.call_sync("org.kde.KWin", "/Scripting", "org.kde.kwin.Scripting", method, args, None,
                          Gio.DBusCallFlags.NONE, 10000, None)
        time.sleep(.7)

    window_script("w.fullScreen = true;")
    refused("a full-screen window on the second screen")
    window_script("w.minimized = true;")
    shows("the full-screen window is minimised")
    window_script("w.minimized = false; w.fullScreen = true;")
    h.connect().call_sync("org.kde.KWin", "/VirtualDesktopManager", "org.kde.KWin.VirtualDesktopManager",
                          "createDesktop", GLib.Variant("(us)", (1, "two")), None, Gio.DBusCallFlags.NONE, 10000, None)
    time.sleep(.5)
    window_script("w.desktops = [workspace.desktops[1]];")
    shows("the full-screen window is on another desktop")
    window_script("w.desktops = [workspace.currentDesktop]; w.fullScreen = false; w.setMaximize(true, true);")

    process = g.shown()
    reads = h.work / "pw-reads"
    before = len(reads.read_text().splitlines())
    time.sleep(3)
    more = len(reads.read_text().splitlines()) - before
    g.stop(process)
    check("while nothing changes, the graph is read at most once in 3 s", more <= 1, f"{more} reads")

    # PipeWire that hangs while the saver shows: the saver ends all the same, with no change told.
    for name, files in (("its monitor hangs and a recording starts", ["hang-monitor", "pw.json"]),
                        ("pw-dump stops answering under a live monitor", ["hang-pw"])):
        process = g.shown()
        for file in files:
            g.set(file, json.dumps(MICROPHONE) if file == "pw.json" else "")
            time.sleep(.2)
        code, took = overlay.ended(process, 9)
        check(f"ends when {name}", code == 0 and took <= 7.0, f"exit {code} after {took:.2f} s")
        g.clear()

    first = g.shown()
    second = g.run()
    code, _ = overlay.ended(second)
    check("a second one does not start while one shows", code == 4 and first.poll() is None, f"exit {code}")
    g.stop(first)

    h.sizes(small=True)
    for name, files in (("the lock screen's signal", ["locked"]), ("AboutToLock", ["about-to-lock"]),
                        ("locked, with no signal", ["locked-quietly", "locked"]),
                        ("something keeping the screen on", ["inhibited"]), ("a recording", ["pw.json"]),
                        ("meeting mode", ["meeting"])):
        process = g.shown()
        for file in files:
            g.set(file, json.dumps(MICROPHONE) if file == "pw.json" else "")
        code, took = overlay.ended(process)
        check(f"ends on {name}", code == 0 and took <= 1.0, f"exit {code} after {took:.2f} s")
        g.clear()
    h.sizes(small=False)

    # The keyboard. The pointer rests on the other screen, which has a window too: without the
    # give-back, KWin hands that window the keyboard.
    def pointer(dx):
        return lambda p: h.input.move(dx, 0)

    def key_end(p):
        g.key()

    def terminate(p):
        p.send_signal(signal.SIGTERM)

    def kill_view(p):
        os.kill(g.view_of(p), signal.SIGKILL)    # our own child's child

    def kill_saver(p):
        p.kill()
        p.wait(5)
        time.sleep(.6)
        g.run("--restore-focus").wait(10)    # what the unit's ExecStopPost does

    for focus, other in ((A, B), (B, A)):
        for name, finish in (("a key", key_end), ("the pointer", pointer(20)), ("being stopped", terminate),
                             ("the view being killed", kill_view), ("the saver being killed", kill_saver)):
            g.work_on(focus, other)
            before = g.typed()
            process = g.shown()
            finish(process)
            overlay.ended(process, 5)
            time.sleep(.7)
            after = g.typed()
            check(f"keys go back to {focus} after {name}", before == [focus] and after == [focus],
                  f"before {before}, after {after}")

    for name, change in (("a screen is removed", "disable"), ("a screen is added", "enable")):
        focus, other = A, B
        if change == "disable":
            g.work_on(focus, other)
        else:
            g.h.doctor(f"output.{B}.disable")
            g.work_on(focus, focus)
        process = g.shown()
        g.h.doctor(f"output.{B}.{change}")
        overlay.ended(process, 5)
        time.sleep(.7)
        after = g.typed()
        check(f"keys go back to {focus} after {name}", after == [focus], f"after {after}")
        if change == "disable":
            g.h.doctor(f"output.{B}.enable")
    h.place(g.windows[B][0].pid, B, full=False)

    # The other screen empty.
    for focus, empty in ((A, B), (B, A)):
        for screen in list(g.windows):
            if screen == empty:
                g.close(screen)
        if focus not in g.windows:
            g.open(focus)
        g.work_on(focus, focus)
        h.input.warp(*POINTS[empty])
        time.sleep(.4)
        process = g.shown()
        g.key()
        overlay.ended(process, 5)
        time.sleep(.7)
        after = g.typed()
        check(f"keys go back to {focus} with the other screen empty", after == [focus], f"after {after}")
        g.open(empty)

    # A window that has gone: KWin's own choice.
    g.work_on(A, B)
    process = g.shown()
    g.close(A)
    g.key()
    overlay.ended(process, 5)
    time.sleep(.7)
    check("the window has gone: KWin's choice stands", process.returncode == 0 and g.typed() == [B],
          f"exit {process.returncode}")
    g.open(A)

    # Never from the lock screen. The stand-in does not lock anything, so what shows it is that the
    # keyboard was NOT moved back to where it came from.
    for name, files in (("locking", ["about-to-lock"]), ("locked", ["locked"])):
        g.work_on(A, B)
        process = g.shown()
        for file in files:
            g.set(file)
        overlay.ended(process, 5)
        time.sleep(.7)
        after = g.typed()
        check(f"the keyboard is left alone when it ends because of {name}", after != [A], f"after {after}")
        g.clear()
    h.doctor("--dpms", "off")
    time.sleep(1)
    started = time.monotonic()
    process = g.run()
    code, _ = overlay.ended(process, 6)
    took = time.monotonic() - started
    state = h.doctor("--dpms", "show")
    check("screen already off: not shown, gone within 2 s, screens stay off",
          code == 4 and took <= 2.0 and state.count("off") >= 2 and ": on" not in state, f"exit {code} after {took:.2f} s")
    h.doctor("--dpms", "on")

    unit = (ROOT / "system" / "systemd" / "nizho-screen-saver.service").read_text().splitlines()
    wanted = ["PartOf=nizho-priority.service", "Slice=session.slice", "MemoryMax=300M", "TimeoutStopSec=5",
              "RuntimeMaxSec=14400", "Restart=no", "NoNewPrivileges=yes",
              "RestrictAddressFamilies=AF_UNIX AF_NETLINK", "KillMode=mixed",
              "ExecStopPost=/usr/libexec/nizho-screen-saver --restore-focus"]
    missing = [line for line in wanted if line not in unit]
    check("the unit has its limits and no [Install]", not missing and "[Install]" not in unit, f"missing {missing}")
    left = (h.work / "run" / "nizho-screen-saver.focus").exists()
    check("no record is left behind", not left)


def main():
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("--view", help="the built view; built into a temporary folder when not given")
    parser.add_argument("--cargo-target", help="cargo's target folder (default: a temporary one)")
    parser.add_argument("--saver", help="another nizho-screen-saver to check")
    parser.add_argument("--only", choices=("typing",), help="this part only")
    args = parser.parse_args()
    needs = [] if args.view else ["cmake"]
    if overlay.missing("cargo", *needs):
        return overlay.skip(overlay.missing("cargo", *needs))
    check = overlay.Checks()
    with tempfile.TemporaryDirectory(prefix="saver-") as temp:
        work = Path(temp)
        view = args.view
        if not view:
            build = work / "build"
            for command in (["cmake", "-S", str(frames.SOURCE), "-B", str(build), "-DCMAKE_BUILD_TYPE=Release"],
                            ["cmake", "--build", str(build), "-j3"]):
                subprocess.run(command, check=True, stdout=subprocess.DEVNULL)
            view = str(build / "nizho-screen-saver-view")
        target = Path(args.cargo_target or work / "target").resolve()
        subprocess.run(["cargo", "build", "-q", "-j3", "--manifest-path", str(ROOT / "nizho-shell" / "Cargo.toml"),
                        "-p", "nizho-screen-saver", "--bins", "--examples"],
                       check=True, env=dict(os.environ, CARGO_TARGET_DIR=str(target)))
        home = work / "session"
        home.mkdir()
        hidden = overlay.Hidden(home, str(Path(view).resolve()))
        try:
            gate = Gate(hidden, str(Path(args.saver or target / "debug" / "nizho-screen-saver").resolve()),
                        str(Path(view).resolve()), str(target / "debug" / "examples" / "fake_desktop"))
            typing(gate, check)
            if not args.only:
                run(gate, check)
        finally:
            hidden.stop()
    print("PASS" if not check.failed else f"FAIL: {check.failed}")
    return 1 if check.failed else 0


if __name__ == "__main__":
    sys.exit(main())
