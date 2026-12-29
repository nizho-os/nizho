#!/usr/bin/env python3
"""Check that nizho-priority starts the screen saver when the computer is not used, only on the
charger, not in meeting mode or switched off, and stops it when someone is back.

Runs on the hidden nested KWin of test-screen-saver-overlay.py with private session and system
buses. UPower and systemd are stand-ins; the stand-in systemd really starts and stops
nizho-screen-saver, with the lock screen and PowerDevil stand-ins of test-screen-saver-gate.py.
nizho-priority sees an empty /sys/fs/cgroup (unshare), so it marks nothing on this computer.
It does not cover a video keeping the screen on (that is KWin's side of the notice).

Run: python3 scripts/test-screen-saver-idle.py --view PROGRAM --bin-dir CARGO_DEBUG_FOLDER [--old PROGRAM]
"""

import argparse
import importlib.util
import os
from pathlib import Path
import re
import signal
import subprocess
import sys
import tempfile
import threading
import time

sys.dont_write_bytecode = True
ROOT = Path(__file__).resolve().parent.parent
_spec = importlib.util.spec_from_file_location("overlay", ROOT / "scripts" / "test-screen-saver-overlay.py")
overlay = importlib.util.module_from_spec(_spec)
_spec.loader.exec_module(overlay)

from gi.repository import Gio, GLib

XML = """<node>
 <interface name="org.freedesktop.systemd1.Manager">
  <method name="StartUnit"><arg type="s" direction="in"/><arg type="s" direction="in"/><arg type="o" direction="out"/></method>
  <method name="StopUnit"><arg type="s" direction="in"/><arg type="s" direction="in"/><arg type="o" direction="out"/></method>
  <method name="SetUnitProperties"><arg type="s" direction="in"/><arg type="b" direction="in"/><arg type="a(sv)" direction="in"/></method>
 </interface>
 <interface name="org.freedesktop.UPower"><property name="OnBattery" type="b" access="read"/></interface>
 <interface name="org.freedesktop.UPower.Device"><property name="Percentage" type="d" access="read"/></interface>
</node>"""
UNIT = "nizho-screen-saver.service"
WAIT = 5    # NIZHO_SAVER_IDLE_SECS
EMPTY_CGROUP = ["unshare", "--user", "--map-root-user", "--mount", "sh", "-c",
                'mount -t tmpfs none /sys/fs/cgroup && exec unshare --user --map-user=%d --map-group=%d "$0"'
                % (os.getuid(), os.getgid())]


class Desktop:
    """The stand-ins for UPower and systemd, and the things the service is told by."""

    def __init__(self, h, bin_dir, view):
        self.h, self.bin = h, bin_dir
        work = h.work
        self.calls, self.saver, self.on_battery = [], None, False
        (work / "bin").mkdir()
        (work / "fake").mkdir()
        (work / "bin" / "pw-dump").write_text("#!/bin/sh\necho '[]'\n")
        (work / "bin" / "pw-dump").chmod(0o755)
        h.env.update(PATH=f"{work / 'bin'}:{h.env['PATH']}", FAKE_DIR=str(work / "fake"), NIZHO_SAVER_VIEW=view,
                     NIZHO_SAVER_SCRIPT=str(ROOT / "desktop" / "screen-saver" / "fullscreen.js"),
                     NIZHO_SAVER_ALLOW_SOFTWARE="1")
        h.start([str(bin_dir / "examples" / "fake_desktop")], "fake.log")
        self.system = subprocess.Popen(["dbus-daemon", f"--config-file={work / 'bus.conf'}", "--print-address=1",
                                        "--nofork"], env=h.env, stdout=subprocess.PIPE, text=True)
        self.system_address = self.system.stdout.readline().strip()
        node = Gio.DBusNodeInfo.new_for_xml(XML)
        systemd, upower, device = node.interfaces
        self.session = h.connect()
        self.power = Gio.DBusConnection.new_for_address_sync(
            self.system_address, Gio.DBusConnectionFlags.AUTHENTICATION_CLIENT
            | Gio.DBusConnectionFlags.MESSAGE_BUS_CONNECTION, None, None)
        self.session.register_object("/org/freedesktop/systemd1", systemd, self.method, None, None)
        self.power.register_object("/org/freedesktop/UPower", upower, None, self.get, None)
        self.power.register_object("/org/freedesktop/UPower/devices/DisplayDevice", device, None, self.get, None)
        self.name(self.session, "org.freedesktop.systemd1")
        self.name(self.power, "org.freedesktop.UPower")
        self.loop = GLib.MainLoop()
        threading.Thread(target=self.loop.run, daemon=True).start()

    @staticmethod
    def bus_call(conn, method, args):
        conn.call_sync("org.freedesktop.DBus", "/org/freedesktop/DBus", "org.freedesktop.DBus", method, args, None,
                       Gio.DBusCallFlags.NONE, 5000, None)

    def name(self, conn, name, own=True):
        self.bus_call(conn, "RequestName" if own else "ReleaseName",
                      GLib.Variant("(su)", (name, 0)) if own else GLib.Variant("(s)", (name,)))

    def get(self, _conn, _sender, _path, _interface, prop):
        return GLib.Variant("b", self.on_battery) if prop == "OnBattery" else GLib.Variant("d", 80.0)

    def method(self, _conn, _sender, _path, _interface, method, args, invocation):
        if method == "SetUnitProperties":
            invocation.return_value(None)
            return
        if args[0] == UNIT:
            self.calls.append((method, time.monotonic()))
            running = self.saver and self.saver.poll() is None
            if method == "StartUnit" and not running:
                self.saver = self.h.start([str(self.bin / "nizho-screen-saver")], f"saver-{len(self.calls)}.log")
            elif method == "StopUnit" and running:
                self.saver.send_signal(signal.SIGTERM)    # KillMode=mixed: the main process only
        invocation.return_value(GLib.Variant("(o)", ("/org/freedesktop/systemd1/job/1",)))

    def battery(self, on):
        self.on_battery = on
        self.power.emit_signal(None, "/org/freedesktop/UPower", "org.freedesktop.DBus.Properties", "PropertiesChanged",
                               GLib.Variant("(sa{sv}as)", ("org.freedesktop.UPower",
                                                           {"OnBattery": GLib.Variant("b", on)}, [])))

    def priority(self, program, log="priority.log", system=True, seconds=str(WAIT), **env):
        env["DBUS_SYSTEM_BUS_ADDRESS"] = self.system_address if system else "unix:path=/nonexistent"
        if seconds:
            env["NIZHO_SAVER_IDLE_SECS"] = seconds
        process = self.h.start([*EMPTY_CGROUP, program], log, **env)
        for _ in range(100):
            if "ready" in (self.h.work / log).read_text():
                break
            time.sleep(.1)
        time.sleep(.3)
        return process

    def prop(self, name, value=None):
        base = ("org.nizho.Priority", "/org/nizho/Priority", "org.freedesktop.DBus.Properties")
        if value is None:
            args = GLib.Variant("(ss)", ("org.nizho.Priority", name))
            return self.session.call_sync(*base, "Get", args, None, Gio.DBusCallFlags.NONE, 5000, None).unpack()[0]
        args = GLib.Variant("(ssv)", ("org.nizho.Priority", name, value))
        self.session.call_sync(*base, "Set", args, None, Gio.DBusCallFlags.NONE, 5000, None)


def run(d, check, program, old):
    h = d.h
    (h.work / "victim.qml").write_text(overlay.VICTIM.replace("Window.FullScreen", "Window.Maximized"))
    for number, screen in enumerate(overlay.SCREENS):
        process = h.start(["qml6", str(h.work / "victim.qml")], f"victim-{number}.log")
        time.sleep(2)
        h.place(process.pid, screen, full=False)

    def touch():
        h.input.move(25, 0)
        time.sleep(.1)
        h.input.move(-25, 0)

    def since(mark):
        return [m for m, _ in d.calls[mark:]]

    def showing():
        return d.saver is not None and d.saver.poll() is None

    def starts(within=WAIT + 3):
        mark, began = len(d.calls), time.monotonic()
        while time.monotonic() - began < within:
            if "StartUnit" in since(mark):
                return d.calls[-1][1] - began
            time.sleep(.05)
        return None

    def stays_off(seconds=WAIT + 3):
        mark = len(d.calls)
        time.sleep(seconds)
        return "StartUnit" not in since(mark) and not showing()

    def stops(mark):
        time.sleep(1.5)
        return "StopUnit" in since(mark) and not showing()

    touch()
    priority = d.priority(program)
    touch()
    took = starts()
    check("starts after the time without use, on the charger", took is not None and WAIT - 1 <= took <= WAIT + 1.5,
          f"{took and round(took, 2)} s with {WAIT} s set")
    time.sleep(2)
    mark = len(d.calls)
    time.sleep(WAIT + 3)
    check("it keeps showing, one attempt for the idle period", showing() and since(mark) == [], f"{since(mark)}")

    mark = len(d.calls)
    touch()
    check("ends when someone is back", stops(mark) and d.saver.returncode == 0, f"{since(mark)}")
    check("and starts again in the next idle period", starts() is not None)
    time.sleep(2)

    mark = len(d.calls)
    d.battery(True)
    check("charger pulled: it ends", stops(mark), f"{since(mark)}")
    check("on battery it does not start", stays_off())
    d.battery(False)
    took = starts()
    check("charger back: it starts after the full time", took is not None and took >= WAIT - 1, f"{took}")
    time.sleep(2)

    mark = len(d.calls)
    d.name(d.session, "org.nizho.Meeting1")
    check("meeting mode on: it ends", stops(mark), f"{since(mark)}")
    check("in meeting mode it does not start", stays_off())
    d.name(d.session, "org.nizho.Meeting1", own=False)
    check("meeting mode off: it starts again", starts() is not None)
    time.sleep(2)

    mark = len(d.calls)
    d.prop("ScreenSaver", GLib.Variant("b", False))
    check("switched off: it ends", stops(mark), f"{since(mark)}")
    saved = h.work / "config" / "nizho" / "screen-saver"
    check("switched off it does not start, and that is saved", stays_off() and saved.read_text().strip() == "off")
    d.prop("ScreenSaver", GLib.Variant("b", True))
    check("switched on: it starts again", starts() is not None and d.prop("ScreenSaver") is True)
    mark = len(d.calls)
    touch()
    stops(mark)

    accepted = []
    for minutes in (3, 5, 10, 15, 20, 25, 30):
        d.prop("ScreenSaverMinutes", GLib.Variant("u", minutes))
        accepted.append(d.prop("ScreenSaverMinutes") == minutes)
    refused = 0
    for minutes in (0, 4, 31, 60):
        try:
            d.prop("ScreenSaverMinutes", GLib.Variant("u", minutes))
        except GLib.Error:
            refused += 1
    check("all seven times accepted, others refused", all(accepted) and refused == 4
          and d.prop("ScreenSaverMinutes") == 30, f"{accepted}, {refused} refused")

    def restart(**kwargs):
        nonlocal priority
        priority.terminate()
        priority.wait(5)
        priority = d.priority(program, **kwargs)

    restart()
    check("the time survives a restart", d.prop("ScreenSaverMinutes") == 30)
    (h.work / "config" / "nizho" / "screen-saver-minutes").write_text("7\n")
    restart(log="times.log", seconds=None, WAYLAND_DEBUG="client")
    check("a bad saved value means 3", d.prop("ScreenSaverMinutes") == 3)
    d.prop("ScreenSaverMinutes", GLib.Variant("u", 10))
    time.sleep(.5)
    # The Rust library prints "get_idle_notification, (new object, milliseconds, seat)".
    asked = re.findall(r"get_(?:input_)?idle_notification\b[^\n]*?, (\d+), wl_seat", (h.work / "times.log").read_text())
    check("a new time reaches KWin without a restart", asked == ["180000", "180000", "600000", "600000"], f"{asked}")

    restart(log="nopower.log", system=False)
    check("power not known (no UPower): it does not start", stays_off())

    def resident(process):
        time.sleep(1)
        status = Path(f"/proc/{process.pid}/status").read_text()
        return int(re.search(r"VmRSS:\s*(\d+)", status).group(1))

    restart()
    now = resident(priority)
    detail = f"{now} kB now, limit 65536"
    if old:
        priority.terminate()
        priority.wait(5)
        priority = d.priority(old, log="old.log")
        before = resident(priority)
        detail = f"{before} kB before, {now} kB now (debug builds compare alike only with each other)"
    check("memory of the service", now < 65536, detail)


def main():
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("--view", help="the built view")
    parser.add_argument("--bin-dir", help="cargo's folder with nizho-priority, nizho-screen-saver "
                                                         "and examples/fake_desktop")
    parser.add_argument("--old", help="an earlier nizho-priority, to compare memory with")
    args = parser.parse_args()
    if not (args.view and args.bin_dir):
        return overlay.skip("--view and --bin-dir: built programs, see docs/TESTING.md")
    if overlay.missing():
        return overlay.skip(overlay.missing())
    check = overlay.Checks()
    with tempfile.TemporaryDirectory(prefix="saver-") as temp:
        work = Path(temp)
        bin_dir = Path(args.bin_dir).resolve()
        hidden = overlay.Hidden(work, args.view)
        desktop = None
        try:
            desktop = Desktop(hidden, bin_dir, str(Path(args.view).resolve()))
            run(desktop, check, str(bin_dir / "nizho-priority"), args.old)
        finally:
            hidden.stop()
            if desktop:
                desktop.loop.quit()
                desktop.system.terminate()
                desktop.system.wait(5)
    print("PASS" if not check.failed else f"FAIL: {check.failed}")
    return 1 if check.failed else 0


if __name__ == "__main__":
    sys.exit(main())
