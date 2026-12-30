#!/usr/bin/env python3
""""60 Hz screen on battery, During video calls", with the built service and stand-ins for everything around it.

  scripts/test-call-rate.py .../nizho-priority        (takes about twelve minutes: the waits are the real ones)

A bus of its own, with a stand-in privacy indicator and UPower on it, and a stand-in kscreen-doctor: no screen of
this computer is asked or changed. The service runs under bwrap with the real control groups hidden. It proves
what the service does, not what a real screen, KWin or a real call do.
"""
import json
import os
import shutil
import signal
import subprocess
import sys
import tempfile
import threading
import time
from pathlib import Path

from gi.repository import Gio, GLib

fails = []


def check(ok, text):
    print(("ok    " if ok else "FAIL  ") + text, flush=True)
    if not ok:
        fails.append(text)


DOCTOR = r'''#!/usr/bin/python3 -I
import json, os, sys
path = os.environ["FAKE_SCREEN"]
s = json.load(open(path))
if sys.argv[1] == "-j":
    modes = [{"id": i, "size": {"width": 2560, "height": 1600}, "refreshRate": r} for i, r in (("1", 60.0), ("2", 165.0), ("3", 120.0))]
    outputs = [{"name": "eDP-1", "enabled": s["on"], "connected": True, "currentModeId": s["mode"], "modes": modes}]
    if s.get("second"):
        outputs.insert(0, {"name": "HDMI-A-1", "enabled": True, "connected": True, "currentModeId": "2", "modes": modes})
    print(json.dumps({"outputs": outputs}))
elif s.get("fail"):
    sys.exit(1)
else:
    assert sys.argv[1].startswith("output.eDP-1.mode."), sys.argv[1]
    s["mode"] = sys.argv[1].rsplit(".", 1)[1]
    s["sets"].append(s["mode"])
    open(path + ".new", "w").write(json.dumps(s))
    os.rename(path + ".new", path)
'''
NODE = """<node>
 <interface name="org.freedesktop.UPower"><property name="OnBattery" type="b" access="read"/><property name="LidIsClosed" type="b" access="read"/></interface>
 <interface name="org.freedesktop.login1.Manager"><signal name="PrepareForSleep"><arg type="b"/></signal></interface>
 <interface name="org.nizho.PrivacyIndicator"><property name="State" type="s" access="read"/><property name="Captures" type="s" access="read"/></interface>
</node>"""


class Stand:
    """One stand-in service with properties, on its own connection so that it can go away."""

    def __init__(self, address, name, path, values):
        self.name, self.path, self.values = name, path, values
        self.bus = Gio.DBusConnection.new_for_address_sync(
            address, Gio.DBusConnectionFlags.AUTHENTICATION_CLIENT | Gio.DBusConnectionFlags.MESSAGE_BUS_CONNECTION, None, None)
        info = Gio.DBusNodeInfo.new_for_xml(NODE).lookup_interface(name)
        self.bus.register_object(path, info, None, lambda *a: self.values[a[4]], None)
        self.bus.call_sync("org.freedesktop.DBus", "/org/freedesktop/DBus", "org.freedesktop.DBus", "RequestName",
                           GLib.Variant("(su)", (name, 0)), None, 0, -1, None)

    def say(self, **values):
        for key, value in values.items():
            self.values[key] = GLib.Variant(self.values[key].get_type_string(), value)
        changed = {key: self.values[key] for key in values}
        self.bus.emit_signal(None, self.path, "org.freedesktop.DBus.Properties", "PropertiesChanged",
                             GLib.Variant("(sa{sv}as)", (self.name, changed, [])))
        self.bus.flush_sync(None)


def main():
    binary = os.path.abspath(sys.argv[1])
    home = tempfile.mkdtemp(prefix="call-rate.")
    procs = []
    try:
        fake = Path(home, "bin")
        fake.mkdir()
        Path(fake, "kscreen-doctor").write_text(DOCTOR)
        Path(fake, "kscreen-doctor").chmod(0o755)
        screen = Path(home, "screen.json")

        def now():
            return json.loads(screen.read_text())

        def put(**change):
            s = now()
            s.update(change)
            screen.write_text(json.dumps(s))

        screen.write_text(json.dumps({"mode": "2", "on": True, "sets": []}))
        conf = Path(home, "bus.conf")
        conf.write_text('<busconfig><type>session</type><listen>unix:tmpdir=/tmp</listen><auth>EXTERNAL</auth><policy context="default">'
                        '<allow send_destination="*" eavesdrop="true"/><allow eavesdrop="true"/><allow own="*"/></policy></busconfig>')
        env = {"PATH": "%s:/usr/bin:/bin" % fake, "HOME": home, "XDG_RUNTIME_DIR": home, "FAKE_SCREEN": str(screen)}
        bus = subprocess.Popen(["dbus-daemon", "--config-file=%s" % conf, "--nofork", "--print-address=1"], env=env, stdout=subprocess.PIPE, text=True)
        procs.append(bus)
        address = bus.stdout.readline().strip()
        assert address.startswith("unix:path=/tmp/"), address
        env["DBUS_SESSION_BUS_ADDRESS"] = env["DBUS_SYSTEM_BUS_ADDRESS"] = address

        loop = GLib.MainLoop()
        threading.Thread(target=loop.run, daemon=True).start()
        power = Stand(address, "org.freedesktop.UPower", "/org/freedesktop/UPower",
                      {"OnBattery": GLib.Variant("b", True), "LidIsClosed": GLib.Variant("b", False)})

        def indicator():
            return Stand(address, "org.nizho.PrivacyIndicator", "/org/nizho/PrivacyIndicator",
                         {"State": GLib.Variant("s", "ok"), "Captures": GLib.Variant("s", "[]")})

        dots = indicator()
        logind = Stand(address, "org.freedesktop.login1.Manager", "/org/freedesktop/login1", {})
        logind.bus.call_sync("org.freedesktop.DBus", "/org/freedesktop/DBus", "org.freedesktop.DBus", "RequestName",
                             GLib.Variant("(su)", ("org.freedesktop.login1", 0)), None, 0, -1, None)

        def sleep(going):
            logind.bus.emit_signal(None, "/org/freedesktop/login1", "org.freedesktop.login1.Manager", "PrepareForSleep", GLib.Variant("(b)", (going,)))
            logind.bus.flush_sync(None)
        camera, mic, free = '[{"kind":"camera"}]', '[{"kind":"microphone"}]', "[]"
        client = Stand.__new__(Stand)
        client.bus = Gio.DBusConnection.new_for_address_sync(
            address, Gio.DBusConnectionFlags.AUTHENTICATION_CLIENT | Gio.DBusConnectionFlags.MESSAGE_BUS_CONNECTION, None, None)

        def ask(method="ScreenRate", args=None):
            got = client.bus.call_sync("org.nizho.Priority", "/org/nizho/Priority", "org.nizho.Priority", method, args, None, 0, 20000, None)
            return got.unpack()

        def until(what, seconds):
            end = time.monotonic() + seconds
            while time.monotonic() < end:
                try:
                    if what():
                        return True
                except GLib.Error:
                    pass
                time.sleep(0.5)
            return False

        log = open(os.path.join(home, "service.log"), "w")

        def start():
            p = subprocess.Popen(["bwrap", "--die-with-parent", "--dev-bind", "/", "/", "--tmpfs", "/sys/fs/cgroup", binary],
                                 env=env, stdout=log, stderr=log)
            procs.append(p)
            check(until(lambda: ask()[0], 15), "the service answers")
            return p

        def inner(p):
            return int(Path("/proc/%d/task/%d/children" % (p.pid, p.pid)).read_text().split()[0])

        def end(p, how):
            os.kill(inner(p), how)
            p.wait(20)

        service = start()
        check(ask() == (True, "off", ""), "off at first: %s" % (ask(),))
        ask("SetScreenRate", GLib.Variant("(s)", ("calls",)))
        check(ask()[1] == "calls" and now()["sets"] == [], "chosen, no call: nothing changes")

        dots.say(Captures=mic)
        time.sleep(24)
        check(now()["sets"] == [], "a microphone alone starts nothing")
        began = time.monotonic()
        dots.say(Captures=camera)
        check(until(lambda: now()["mode"] == "1", 35) and time.monotonic() - began >= 19,
              "60 Hz after %.0f s of camera" % (time.monotonic() - began))
        check(ask()[2] == "call", "said: %s" % ask()[2])

        power.say(OnBattery=False)
        time.sleep(9)
        check(now()["mode"] == "1" and ask()[2] == "plugged-in-call", "plugged in during the call: stays (%s)" % ask()[2])

        end(service, signal.SIGKILL)
        service = start()
        time.sleep(9)
        check(now()["sets"] == ["1"], "killed and started again in the call: no change of rate (%s)" % now()["sets"])

        dots.say(Captures=mic)
        time.sleep(5)
        dots.say(Captures=free)
        began = time.monotonic()
        check(until(lambda: now()["mode"] == "2", 140) and time.monotonic() - began >= 118,
              "the former mode %.0f s after everything is free" % (time.monotonic() - began))

        dots.say(Captures=camera)
        time.sleep(24)
        power.say(OnBattery=True)
        time.sleep(9)
        check(now()["sets"] == ["1", "2"] and ask()[2] == "started-plugged", "a call begun on the charger, then unplugged: nothing (%s)" % ask()[2])

        # sign-out in a call that was lowered
        end(service, signal.SIGKILL)
        dots.say(Captures=free)
        service = start()
        dots.say(Captures=camera)
        check(until(lambda: now()["mode"] == "1", 35), "lowered again")
        end(service, signal.SIGTERM)
        check(now()["mode"] == "2", "given back when the session ends")

        service = start()
        check(until(lambda: now()["mode"] == "1", 40), "lowered again after signing in during a call")
        end(service, signal.SIGKILL)
        dots.say(Captures=free)
        service = start()
        check(until(lambda: now()["mode"] == "2", 15), "killed, the call over meanwhile: given back at the next start")

        # the person picks another mode in the middle
        dots.say(Captures=camera)
        check(until(lambda: now()["mode"] == "1", 35), "lowered again")
        put(mode="3")
        power.say(LidIsClosed=True)
        time.sleep(8)
        check(now()["mode"] == "3", "a mode picked by hand is left alone during the call")

        # the indicator goes away in a call; the screen is off when the call ends and comes back with no event
        put(mode="2")
        end(service, signal.SIGKILL)
        dots.say(Captures=free)
        os.remove(os.path.join(home, ".local/state/nizho/screen-60hz")) if os.path.exists(os.path.join(home, ".local/state/nizho/screen-60hz")) else None
        service = start()
        dots.say(Captures=camera)
        check(until(lambda: now()["mode"] == "1", 35), "lowered again")
        put(on=False)
        check(ask()[2] == "screen-off", "said with the built-in screen off: %s" % ask()[2])
        dots.bus.close_sync(None)
        time.sleep(128)
        check(now()["mode"] == "1", "the screen is off: nothing to set yet")
        put(on=True)
        check(until(lambda: now()["mode"] == "2", 40), "the indicator gone and the screen back: the former mode, with no event")

        put(fail=True)
        try:
            ask("SetScreenRate", GLib.Variant("(s)", ("always",)))
            refused = False
        except GLib.Error:
            refused = True
        check(refused and ask()[1] == "calls", "a screen that refuses: an error, and the choice stays (%s)" % (ask(),))
        put(fail=False)
        ask("SetScreenRate", GLib.Variant("(s)", ("always",)))
        check(now()["mode"] == "1" and ask()[2] == "until-plug", "Always, on battery")
        ask("SetScreenRate", GLib.Variant("(s)", ("off",)))
        check(now()["mode"] == "2" and ask()[2] == "", "Off gives it back at once")

        # sleep in the middle of a call (the signal only: a real suspend also stops the service's clock)
        dots = indicator()
        ask("SetScreenRate", GLib.Variant("(s)", ("calls",)))
        put(sets=[])
        dots.say(Captures=camera)
        check(until(lambda: now()["mode"] == "1", 35), "sleep: lowered")
        sleep(True)
        time.sleep(3)
        sleep(False)
        time.sleep(9)
        check(now()["sets"] == ["1"], "woken still in the call: no change (%s)" % now()["sets"])
        sleep(True)
        dots.say(Captures=free)
        time.sleep(3)
        sleep(False)
        check(until(lambda: now()["mode"] == "2", 140) and now()["sets"] == ["1", "2"], "asleep, the call gone: the former mode after waking (%s)" % now()["sets"])

        # a second screen unplugged during a call: no event reaches the service
        put(sets=[], second=True)
        dots.say(Captures=camera)
        check(until(lambda: now()["mode"] == "1", 35), "second screen: the built-in one lowered")
        put(second=False)
        time.sleep(3)
        dots.say(Captures=free)
        check(until(lambda: now()["mode"] == "2", 140) and now()["sets"] == ["1", "2"], "unplugged in the call: the built-in screen returns after it (%s)" % now()["sets"])
        loop.quit()
    finally:
        for p in reversed(procs):
            if p.poll() is None:
                p.kill()
                p.wait()
        shutil.rmtree(home, ignore_errors=True)
    print("%d failed" % len(fails))
    return 1 if fails else 0


sys.exit(main())
