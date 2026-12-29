#!/usr/bin/env python3
"""Check the screen saver with the real lock screen of KWin and, when their programs are given, over a
real Plasma panel with Crest and the camera and microphone dots.

lock     two screens. The saver shows, then the computer locks: when asked to, and by itself after its
         own time. No picture taken from then on may show the window underneath, and locking may not
         take longer than without the saver.
desktop  a top bar, Crest with its line always there, the dots and a window. The saver covers them,
         also when the bar changes to hidden, the battery gets low or a window goes full screen
         meanwhile, and afterwards they are back.

Hidden KWin sessions with their own bus, home and runtime folder; nothing of the running session is
used and no password is asked or given (a locked session is simply ended). PowerDevil and PipeWire
are stand-ins. The results are of this computer's KWin, not of the image.

  python3 scripts/test-screen-saver-live.py --view PROGRAM --saver PROGRAM \\
      [--desktop EDGE CREST/nizho-crest DOTS/nizho-privacy-dots] [--keep FOLDER]

EDGE, CREST and DOTS are built as test-crest-bar-live.py says.
"""

import argparse
import importlib.util
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import threading
import time

sys.dont_write_bytecode = True
ROOT = Path(__file__).resolve().parent.parent


def load(name, file):
    spec = importlib.util.spec_from_file_location(name, ROOT / "scripts" / file)
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


overlay = load("overlay", "test-screen-saver-overlay.py")

from gi.repository import Gio, GLib
import numpy as np

AGENT = "org.kde.Solid.PowerManagement.PolicyAgent"
AGENT_XML = f"""<node><interface name="{AGENT}"><method name="HasInhibition">
<arg type="u" direction="in"/><arg type="b" direction="out"/></method></interface></node>"""
LOCKER = ("org.freedesktop.ScreenSaver", "/ScreenSaver", "org.freedesktop.ScreenSaver")


def tools(folder):
    """A pw-dump that hears nothing."""
    folder.mkdir(exist_ok=True)
    (folder / "pw-dump").write_text("#!/bin/sh\necho '[]'\n")
    (folder / "pw-dump").chmod(0o755)


def power(connection):
    """PowerDevil's answer: nothing keeps the screen on."""
    interface = Gio.DBusNodeInfo.new_for_xml(AGENT_XML).interfaces[0]
    connection.register_object("/org/kde/Solid/PowerManagement/PolicyAgent", interface,
                               lambda *a: a[-1].return_value(GLib.Variant("(b)", (False,))), None, None)
    connection.call_sync("org.freedesktop.DBus", "/org/freedesktop/DBus", "org.freedesktop.DBus", "RequestName",
                         GLib.Variant("(su)", (AGENT, 0)), None, Gio.DBusCallFlags.NONE, 5000, None)


def magenta(picture):
    p = np.asarray(picture)
    return int(((p[..., 0] > 200) & (p[..., 1] < 60) & (p[..., 2] > 200)).sum())


class Locking:
    """A session whose KWin really locks."""

    def __init__(self, work, view, saver, minutes=None):
        (work / "config").mkdir(mode=0o700)
        rc = "[Daemon]\nLockGrace=0\n" + (f"Autolock=true\nTimeout={minutes}\n" if minutes else "Autolock=false\n")
        (work / "config" / "kscreenlockerrc").write_text(rc)
        self.h = h = overlay.Hidden(work, view, locks=True)
        self.saver_program = saver
        tools(work / "bin")
        h.env.update(PATH=f"{work / 'bin'}:{h.env['PATH']}", NIZHO_SAVER_VIEW=view, NIZHO_SAVER_ALLOW_SOFTWARE="1",
                     NIZHO_SAVER_SCRIPT=str(ROOT / "desktop" / "screen-saver" / "fullscreen.js"))
        self.bus = h.connect()
        power(self.bus)
        (work / "victim.qml").write_text(overlay.VICTIM.replace("Window.FullScreen", "Window.Maximized"))
        self.logs = []
        for number, screen in enumerate(overlay.SCREENS):
            log = work / f"victim-{number}.log"
            process = h.start(["qml6", str(work / "victim.qml")], log.name)
            for _ in range(100):
                if "ready" in log.read_text():
                    break
                time.sleep(.1)
            time.sleep(1)
            h.place(process.pid, screen, full=False)
            self.logs.append(log)

    def ask(self, method):
        reply = self.bus.call_sync(*LOCKER, method, None, None, Gio.DBusCallFlags.NONE, 10000, None)
        return reply.unpack()

    def locked(self):
        return self.ask("GetActive")[0]

    def got(self):
        return sum(log.read_text().count("got ") for log in self.logs)

    def key(self):
        self.h.input.key(overlay.KEY_A, 1)
        time.sleep(.05)
        self.h.input.key(overlay.KEY_A, 0)

    def show(self):
        saver = self.h.start([self.saver_program], "saver.log")
        time.sleep(3)
        if saver.poll() is not None:
            sys.exit(f"the saver did not show: {saver.returncode} {(self.h.work / 'saver.log').read_text()}")
        return saver

    def under(self):
        """How much of the windows underneath can be seen."""
        return sum(magenta(self.h.capture(s)) for s in overlay.SCREENS)

    def watch(self, seconds, keep=None):
        """Pictures of both screens, one after the other: (locked already when it was taken, seen underneath)."""
        out, end = [], time.monotonic() + seconds
        while time.monotonic() < end:
            for screen in overlay.SCREENS:
                before = self.locked()
                picture = self.h.capture(screen)
                out.append((before, magenta(picture)))
                if keep and before:
                    picture.save(Path(keep) / f"locked-{screen}.png")
        return out


def lock_checks(view, saver, check, keep):
    def session(name, run, **kw):
        with tempfile.TemporaryDirectory(prefix="saver-") as temp:
            s = Locking(Path(temp), view, saver, **kw)
            loop = GLib.MainLoop()
            threading.Thread(target=loop.run, daemon=True).start()
            try:
                run(s)
            finally:
                s.h.stop()
                loop.quit()

    took = {}

    def lock(s, name):
        """Returns pictures from the moment the lock was asked for, before it is there."""
        started, seen = time.monotonic(), []
        s.bus.call(*LOCKER, "Lock", None, None, Gio.DBusCallFlags.NONE, 10000, None, None)
        while not s.locked() and time.monotonic() - started < 10:
            seen.append(magenta(s.h.capture("Virtual-1")))
        took[name] = time.monotonic() - started
        return seen

    def plain(s):
        check("the windows are seen before anything", s.under() > 100000)
        lock(s, "without")
        code = overlay.ended(s.h.start([saver], "refused.log"))[0]
        check("while the screen is locked the saver does not start", code == 4, f"exit {code}")

    def asked(s):
        process = s.show()
        check("the saver covers both screens", s.under() == 0)
        before = s.got()
        early = lock(s, "with")
        check("while the lock screen comes, no picture shows a window underneath", len(early) >= 3 and max(early) == 0,
              f"{len(early)} pictures")
        code, gone = overlay.ended(process)
        check("locked: the saver ends at once", code == 0 and gone < 1, f"exit {code} after {gone:.2f} s")
        seen = s.watch(4, keep)
        locked = [m for was, m in seen if was]
        check("once locked, no picture shows a window underneath", len(locked) >= 4 and max(locked) == 0,
              f"{len(locked)} pictures, at most {max(locked, default=-1)} pixels of it")
        s.key()
        time.sleep(.5)
        check("a key goes to the lock screen, not to a window", s.got() == before and s.locked())
        left = subprocess.run(["pgrep", "-P", str(process.pid)], capture_output=True, text=True).stdout.split()
        check("no program of the saver is left", not left, f"{left}")

    def itself(s):
        s.h.input.move(5, 0)
        used = time.monotonic()
        process = s.show()
        while not s.locked() and time.monotonic() - used < 30:
            time.sleep(.05)
        after = time.monotonic() - used
        code, gone = overlay.ended(process)
        check("with the saver showing, the computer locks by itself at its own time", 10 <= after <= 15,
              f"{after:.1f} s, 12 s set")
        check("and the saver ends", code == 0 and gone < 1, f"exit {code} after {gone:.2f} s")
        seen = [m for was, m in s.watch(2) if was]
        check("no picture shows a window underneath", bool(seen) and max(seen) == 0, f"{len(seen)} pictures")

    session("plain", plain)
    session("asked", asked)
    check("the saver does not hold up locking", took["with"] < took["without"] + .3 and took["with"] < 1,
          f"{took['with']:.3f} s with it, {took['without']:.3f} s without")
    session("itself", itself, minutes=0.2)


def desktop_checks(programs, view, saver, check, keep):
    edge, crest, dots = programs
    bar = load("crest_bar_live", "test-crest-bar-live.py")
    s = bar.Desk(edge)
    work = Path(s.home)

    def picture(name):
        path = Path(keep or work) / f"{name}.png"
        path.unlink(missing_ok=True)
        bar.shot(s, str(path))
        from PIL import Image
        return np.asarray(Image.open(path).convert("RGB")).astype(int)

    def rough(p):
        """The saver is soft everywhere outside the mark: how much of the top and bottom strip is not."""
        return sum(int((np.abs(np.diff(strip, axis=axis)).max(axis=2) > 12).sum())
                   for strip in (p[:80], p[-90:]) for axis in (0, 1))

    try:
        # Its session bus is also its system bus: UPower there, a laptop on battery, for Crest's sake.
        battery = s.spawn("upower", sys.executable, __file__, "--stand-in", "upower", stdin=subprocess.PIPE, text=True)
        bar.start_dots(s, dots)
        bar.rest(s, "always")
        s.plasma("none")
        s.window("low")
        s.start_crest(crest)
        time.sleep(3)
        tools(work / "bin")
        connection = Gio.DBusConnection.new_for_address_sync(
            s.env["DBUS_SESSION_BUS_ADDRESS"], Gio.DBusConnectionFlags.AUTHENTICATION_CLIENT
            | Gio.DBusConnectionFlags.MESSAGE_BUS_CONNECTION, None, None)
        power(connection)
        loop = GLib.MainLoop()
        threading.Thread(target=loop.run, daemon=True).start()
        before = picture("desktop-before")
        check("the bar and the line of Crest are there", rough(before) > 500 and bool(bar.windows(s, bar.LINE)),
              f"{rough(before)} sharp places, line {bar.windows(s, bar.LINE)}")
        s.env.update(NIZHO_SAVER_VIEW=view, NIZHO_SAVER_ALLOW_SOFTWARE="1", LIBGL_ALWAYS_SOFTWARE="1",
                     __EGL_VENDOR_LIBRARY_FILENAMES="/usr/share/glvnd/egl_vendor.d/50_mesa.json",
                     NIZHO_SAVER_SCRIPT=str(ROOT / "desktop" / "screen-saver" / "fullscreen.js"))
        # The saver asks the lock screen; this KWin has none.
        s.spawn("locker", sys.executable, __file__, "--stand-in", "locker")
        time.sleep(.5)
        process = s.spawn("saver", saver)
        time.sleep(3)
        check("the saver shows", process.poll() is None, s.out("saver")[-200:])
        check("it covers the bar, the line, the window", rough(picture("saver-over-desktop")) == 0,
              f"{rough(picture('saver-over-desktop'))} sharp places")

        def still(what):
            time.sleep(1.5)
            n = rough(picture("saver-" + what.replace(" ", "-")))
            check(f"still covered: {what}", process.poll() is None and n == 0, f"{n} sharp places")

        battery.stdin.write(json.dumps({"Percentage": 9}) + "\n")
        battery.stdin.flush()
        still("the battery is low")
        s.script("panels()[0].hiding='dodgewindows'")
        still("the bar changes to hidden")
        s.window("full")
        still("a window goes full screen")
        s.script("panels()[0].hiding='none'")
        still("the bar is shown again")
        s.stop([p for p in s.procs if p.args[-1].endswith("w-full.qml")][-1])
        s.hand("Move", 700, 500)
        s.hand("Move", 760, 540)
        code, gone = overlay.ended(process)
        check("the pointer ends it", code == 0 and gone < 1.5, f"exit {code} after {gone:.2f} s")
        time.sleep(2)
        check("the bar and the line are back", rough(picture("desktop-after")) > 500 and bool(bar.windows(s, bar.LINE)))
        loop.quit()
    finally:
        s.close()


def never_locked():
    """org.freedesktop.ScreenSaver of a session that is not locked, on the bus of this environment."""
    xml = ("<node><interface name='org.freedesktop.ScreenSaver'><method name='GetActive'>"
           "<arg type='b' direction='out'/></method></interface></node>")
    bus = Gio.bus_get_sync(Gio.BusType.SESSION)
    bus.register_object(LOCKER[1], Gio.DBusNodeInfo.new_for_xml(xml).interfaces[0],
                        lambda *a: a[-1].return_value(GLib.Variant("(b)", (False,))), None, None)
    Gio.bus_own_name_on_connection(bus, LOCKER[0], 0, None, None)
    GLib.MainLoop().run()


def main():
    if sys.argv[1:2] == ["--stand-in"]:
        if "/tmp/" not in os.environ.get("DBUS_SESSION_BUS_ADDRESS", ""):
            sys.exit("refusing: not a test bus")
        return never_locked() if sys.argv[2] == "locker" else load("bar", "test-crest-bar-live.py").upower()
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("--view")
    parser.add_argument("--saver")
    parser.add_argument("--desktop", nargs=3, metavar=("EDGE", "CREST", "DOTS"))
    parser.add_argument("--only", choices=("lock", "desktop"))
    parser.add_argument("--keep", help="folder for the pictures taken")
    args = parser.parse_args()
    if not (args.view and args.saver):
        return overlay.skip("--view and --saver: built programs, see docs/TESTING.md")
    if overlay.missing():
        return overlay.skip(overlay.missing())
    check = overlay.Checks()
    view, saver = (str(Path(p).resolve()) for p in (args.view, args.saver))
    if args.only != "desktop":
        lock_checks(view, saver, check, args.keep)
    if args.desktop and args.only != "lock":
        desktop_checks([str(Path(p).resolve()) for p in args.desktop], view, saver, check, args.keep)
    print("PASS" if not check.failed else f"FAIL: {check.failed}")
    return 1 if check.failed else 0


if __name__ == "__main__":
    sys.exit(main())
