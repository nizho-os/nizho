#!/usr/bin/env python3
"""The battery saver switch, with the built programs and Fedora's own tuned-ppd. Offline and unprivileged.

  scripts/test-battery-saver-live.py NIZHO-PRIORITY NIZHO-SETTINGS TUNED [NAME...]

TUNED is a folder with Fedora's packages tuned, tuned-ppd, python3-dbus, python3-inotify and python3-pyasyncore
unpacked over each other. The real tuned-ppd, the real nizho-priority and the real Settings window (on a hidden
screen, clicked with a real pointer) run on a bus of their own under bwrap. tuned itself, UPower, polkit, the user's
systemd and the notifications are stand-ins, and so are the files under /sys. Nothing of this computer is asked or
changed. It proves how the programs work together in every order of events, not what a real laptop then saves.
"""
import ctypes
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

PPD = "org.freedesktop.UPower.PowerProfiles"
PPD_PATH = "/org/freedesktop/UPower/PowerProfiles"
OURS, OUR_PATH = "org.nizho.Priority", "/org/nizho/Priority"
APP = "app-org.example.Reader-1.scope"
CONF = """[main]
default=balanced
battery_detection=true
sysfs_acpi_monitor=true
[profiles]
power-saver=powersave
balanced=balanced
performance=throughput-performance
[battery]
balanced=nizho-balanced-battery
power-saver=nizho-powersave
"""
PLATFORM = {"powersave": "quiet", "nizho-powersave": "quiet", "balanced": "balanced", "nizho-balanced-battery": "balanced",
            "throughput-performance": "performance"}
NODE = """<node>
 <interface name="org.freedesktop.UPower"><property name="OnBattery" type="b" access="read"/><property name="LidIsClosed" type="b" access="read"/></interface>
 <interface name="org.freedesktop.UPower.Device"><property name="Percentage" type="d" access="read"/></interface>
 <interface name="com.redhat.tuned.control">
  <method name="switch_profile"><arg type="s" direction="in"/><arg type="(bs)" direction="out"/></method>
  <method name="active_profile"><arg type="s" direction="out"/></method>
  <method name="recommend_profile"><arg type="s" direction="out"/></method>
  <method name="profiles"><arg type="as" direction="out"/></method>
  <signal name="profile_changed"><arg type="s"/><arg type="b"/><arg type="s"/></signal>
 </interface>
 <interface name="org.freedesktop.PolicyKit1.Authority"><method name="CheckAuthorization">
  <arg type="(sa{sv})" direction="in"/><arg type="s" direction="in"/><arg type="a{ss}" direction="in"/><arg type="u" direction="in"/><arg type="s" direction="in"/>
  <arg type="(bba{ss})" direction="out"/></method></interface>
 <interface name="org.freedesktop.systemd1.Manager"><method name="SetUnitProperties">
  <arg type="s" direction="in"/><arg type="b" direction="in"/><arg type="a(sv)" direction="in"/></method></interface>
 <interface name="org.freedesktop.Notifications"><method name="Notify">
  <arg type="s" direction="in"/><arg type="u" direction="in"/><arg type="s" direction="in"/><arg type="s" direction="in"/><arg type="s" direction="in"/>
  <arg type="as" direction="in"/><arg type="a{sv}" direction="in"/><arg type="i" direction="in"/><arg type="u" direction="out"/></method></interface>
</node>"""
INFO = Gio.DBusNodeInfo.new_for_xml(NODE)
# tuned-ppd only asks whether it is root; nothing it does here needs that.
AS_ROOT = "import os, runpy, sys; os.geteuid = lambda: 0; sys.argv = sys.argv[1:]; runpy.run_path(sys.argv[0], run_name='__main__')"
BUS = ('<busconfig><type>session</type><listen>unix:path=%s</listen><auth>EXTERNAL</auth><policy context="default">'
       '<allow send_destination="*" eavesdrop="true"/><allow eavesdrop="true"/><allow own="*"/></policy></busconfig>')


def connect(address):
    flags = Gio.DBusConnectionFlags.AUTHENTICATION_CLIENT | Gio.DBusConnectionFlags.MESSAGE_BUS_CONNECTION
    return Gio.DBusConnection.new_for_address_sync(address, flags, None, None)


def until(what, seconds=8.0, step=0.05):
    end = time.monotonic() + seconds
    while time.monotonic() < end:
        try:
            if what():
                return True
        except (GLib.Error, OSError):
            pass
        time.sleep(step)
    return False


SWITCH = (835, 222)  # the middle of the battery saver's switch in a window of 900 x 1000


class Bench:
    """One computer: `reply` and `signal` say when tuned answers a switch and when it reports it (in ms after the
    call); `platform` when the kernel reports the new platform profile (None: not at all)."""

    def __init__(self, tuned, reply=0, signal=300, platform=None, on_battery=True, percent=80.0, base="balanced", ppd=True, refuse=False, no_limits=False):
        self.home = Path(tempfile.mkdtemp(prefix="saver.", dir="/tmp"))
        self.tuned_root, self.reply, self.signal, self.platform, self.refuse = Path(tuned), reply, signal, platform, refuse
        self.no_limits, self.asked = no_limits, 0
        self.active, self.switches, self.caps, self.notices, self.procs = "nizho-balanced-battery" if on_battery else "balanced", [], {}, 0, []
        self.values = {"OnBattery": GLib.Variant("b", on_battery), "LidIsClosed": GLib.Variant("b", False), "Percentage": GLib.Variant("d", percent)}
        self.address = "unix:path=%s/bus" % self.home
        for d in ("etc", "acpi", "cgroup/user.slice/user-{0}.slice/user@{0}.service/app.slice/".format(os.getuid()) + APP, "run", "log", "tuned", "programs"):
            (self.home / d).mkdir(parents=True)
        (self.home / "bus.conf").write_text(BUS % (self.home / "bus"))
        (self.home / "etc/ppd.conf").write_text(CONF)
        (self.home / "etc/ppd_base_profile").write_text(base + "\n")
        (self.home / "acpi/platform_profile").write_text("balanced\n")
        self.kernel = open(self.home / "acpi/platform_profile", "r+")  # stays open: its writes look like the kernel's own
        self.procs.append(subprocess.Popen(["dbus-daemon", "--config-file=%s" % (self.home / "bus.conf"), "--nofork", "--nopidfile"], env={}))
        assert until(lambda: connect(self.address)), "no bus"
        self.context, self.lock = GLib.MainContext(), threading.Lock()
        ready = threading.Event()

        def serve():
            self.context.push_thread_default()
            self.bus = connect(self.address)
            for name, path, *faces in (("org.freedesktop.UPower", "/org/freedesktop/UPower", "org.freedesktop.UPower"),
                                       ("org.freedesktop.UPower", "/org/freedesktop/UPower/devices/DisplayDevice", "org.freedesktop.UPower.Device"),
                                       ("com.redhat.tuned", "/Tuned", "com.redhat.tuned.control"),
                                       ("org.freedesktop.PolicyKit1", "/org/freedesktop/PolicyKit1/Authority", "org.freedesktop.PolicyKit1.Authority"),
                                       ("org.freedesktop.systemd1", "/org/freedesktop/systemd1", "org.freedesktop.systemd1.Manager"),
                                       ("org.freedesktop.Notifications", "/org/freedesktop/Notifications", "org.freedesktop.Notifications")):
                self.bus.register_object(path, INFO.lookup_interface(faces[0]), self.called, lambda *a: self.values[a[4]], None)
                self.bus.call_sync("org.freedesktop.DBus", "/org/freedesktop/DBus", "org.freedesktop.DBus", "RequestName",
                                   GLib.Variant("(su)", (name, 0)), None, 0, -1, None)
            ready.set()
            self.loop = GLib.MainLoop(self.context)
            self.loop.run()

        threading.Thread(target=serve, daemon=True).start()
        assert ready.wait(10)
        self.client = connect(self.address)
        if ppd:
            self.start_ppd()

    def later(self, ms, what):
        source = GLib.timeout_source_new(ms)
        source.set_callback(lambda *a: what() and False)
        source.attach(self.context)

    def called(self, _bus, _sender, _path, _face, method, args, call):
        args = args.unpack()
        if method == "switch_profile":
            self.switches.append(args[0])
            if self.refuse:
                call.return_value(GLib.Variant("((bs))", ((False, "made up"),)))
                return
            self.active = args[0]
            new = PLATFORM[args[0]]
            # tuned's own write: open, write, close
            (self.home / "acpi/platform_profile").write_text(new + "\n")
            self.later(self.reply, lambda: call.return_value(GLib.Variant("((bs))", ((True, "OK"),))))
            self.later(self.signal, lambda: self.bus.emit_signal(None, "/Tuned", "com.redhat.tuned.control", "profile_changed",
                                                                 GLib.Variant("(sbs)", (args[0], True, "OK"))))
            if self.platform is not None:
                self.later(self.platform, self.kernel_reports)
        elif method == "active_profile":
            call.return_value(GLib.Variant("(s)", (self.active,)))
        elif method == "recommend_profile":
            call.return_value(GLib.Variant("(s)", ("balanced",)))
        elif method == "profiles":
            call.return_value(GLib.Variant("(as)", (list(PLATFORM),)))
        elif method == "CheckAuthorization":
            call.return_value(GLib.Variant("((bba{ss}))", ((True, False, {}),)))
        elif method == "SetUnitProperties":
            self.asked += 1
            if self.no_limits:
                call.return_dbus_error("org.freedesktop.systemd1.NoSuchUnit", "made up")
                return
            self.caps[args[0]] = args[2][0][1]
            call.return_value(None)
        elif method == "Notify":
            self.notices += 1
            call.return_value(GLib.Variant("(u)", (self.notices,)))

    def kernel_reports(self, profile=None):
        """The kernel says that the platform profile changed: to `profile` (a key of the laptop), or the one there is."""
        text = (profile or (self.home / "acpi/platform_profile").read_text().strip()) + "\n"
        os.pwrite(self.kernel.fileno(), text.encode(), 0)
        os.ftruncate(self.kernel.fileno(), len(text))

    def say(self, path="/org/freedesktop/UPower", face="org.freedesktop.UPower", **values):
        for key, value in values.items():
            self.values[key] = GLib.Variant(self.values[key].get_type_string(), value)
        self.bus.emit_signal(None, path, "org.freedesktop.DBus.Properties", "PropertiesChanged",
                             GLib.Variant("(sa{sv}as)", (face, {k: self.values[k] for k in values}, [])))
        self.bus.flush_sync(None)

    def percent(self, value):
        self.say("/org/freedesktop/UPower/devices/DisplayDevice", "org.freedesktop.UPower.Device", Percentage=float(value))

    def run(self, name, *command, extra=(), **env):
        log = open(self.home / "log" / (name + ".log"), "a")
        base = ["bwrap", "--unshare-user", "--unshare-net", "--die-with-parent", "--dev-bind", "/", "/", "--tmpfs", "/run",
                "--bind", str(self.home / "acpi"), "/sys/firmware/acpi", "--bind", str(self.home / "cgroup"), "/sys/fs/cgroup"]
        if command[0].startswith("/run/") or not command[0].startswith("/usr/") and "/" in command[0]:  # /run is hidden
            place = self.home / "programs" / Path(command[0]).name
            place.touch()
            base += ["--ro-bind", command[0], str(place)]
            command = (str(place), *command[1:])
        clean = {"PATH": "/usr/bin:/bin", "HOME": str(self.home), "XDG_RUNTIME_DIR": str(self.home / "run"), "LANG": "C.UTF-8",
                 "DBUS_SESSION_BUS_ADDRESS": self.address, "DBUS_SYSTEM_BUS_ADDRESS": self.address, **env}
        p = subprocess.Popen([*base, *extra, *command], env=clean, stdout=log, stderr=log)
        self.procs.append(p)
        return p

    def start_ppd(self):
        site = "usr/lib/python3.14/site-packages"
        root = self.home / "tuned"
        path = ":".join(str(root / d) for d in (site, site.replace("lib/", "lib64/"), site + "/asyncore"))
        # /etc/tuned does not exist on every computer: a /etc of its own, with this computer's behind it.
        extra = ["--tmpfs", "/etc", "--ro-bind", "/etc/passwd", "/etc/passwd", "--ro-bind", "/etc/ld.so.cache", "/etc/ld.so.cache",
                 "--bind", str(self.home / "etc"), "/etc/tuned", "--tmpfs", "/var/log", "--ro-bind", str(self.tuned_root), str(root)]
        self.ppd = self.run("ppd", "python3", "-s", "-c", AS_ROOT, str(root / "usr/bin/tuned-ppd"), "-D", extra=extra, PYTHONPATH=path, PYTHONDONTWRITEBYTECODE="1")
        assert until(lambda: self.get(PPD, PPD_PATH, "ActiveProfile")), "tuned-ppd does not answer:\n" + self.log("ppd")[-1500:]

    def start_priority(self, program):
        self.program = program
        self.priority = self.run("priority", str(program))
        assert until(lambda: self.get(OURS, OUR_PATH, "Active") is not None), "nizho-priority does not answer:\n" + self.log("priority")

    def stop(self, process, how=signal.SIGTERM):
        child = Path("/proc/%d/task/%d/children" % (process.pid, process.pid)).read_text().split()
        os.kill(int(child[0]), how)
        process.wait(15)

    def log(self, name):
        path = self.home / "log" / (name + ".log")
        return path.read_text(errors="replace") if path.exists() else ""

    def get(self, name, path, prop, face=None):
        return self.client.call_sync(name, path, "org.freedesktop.DBus.Properties", "Get", GLib.Variant("(ss)", (face or name, prop)),
                                     None, Gio.DBusCallFlags.NO_AUTO_START, 15000, None).unpack()[0]

    def set(self, name, path, prop, value):
        self.client.call_sync(name, path, "org.freedesktop.DBus.Properties", "Set", GLib.Variant("(ssv)", (name, prop, value)),
                              None, Gio.DBusCallFlags.NO_AUTO_START, 15000, None)

    def saver(self, on):
        """Turns it on or off the way busctl would. The error's text, or nothing."""
        try:
            self.set(OURS, OUR_PATH, "BatterySaver", GLib.Variant("b", on))
        except GLib.Error as e:
            return e.message
        return ""

    def state(self):
        return {"active": self.get(OURS, OUR_PATH, "Active"), "manual": self.get(OURS, OUR_PATH, "BatterySaver"),
                "profile": self.get(PPD, PPD_PATH, "ActiveProfile"), "tuned": self.active, "holds": len(self.get(PPD, PPD_PATH, "ActiveProfileHolds")),
                "base": (self.home / "etc/ppd_base_profile").read_text().strip(), "limited": self.caps.get(APP) == 500000}

    def close(self):
        for p in reversed(self.procs):
            p.kill()
            p.wait()
        self.loop.quit()
        self.kernel.close()
        shutil.rmtree(self.home, ignore_errors=True)


class Window:
    """Settings on the Battery page, on a hidden screen of its own."""

    def __init__(self, bench, program, page="Battery"):
        self.bench = bench
        r, w = os.pipe()
        self.x = subprocess.Popen(["Xvfb", "-displayfd", str(w), "-screen", "0", "1000x1100x24", "-nolisten", "tcp"], pass_fds=[w],
                                  stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, env={"PATH": "/usr/bin"})
        os.close(w)
        self.display = ":" + os.read(r, 16).decode().strip()
        os.close(r)
        bench.procs.append(self.x)
        self.settings = bench.run("settings", str(program), "--page", page, DISPLAY=self.display, GDK_BACKEND="x11", GSK_RENDERER="cairo",
                                  NIZHO_SETTINGS_SIZE="900x1000", GTK_A11Y="none", GSETTINGS_BACKEND="memory")

    def pixel(self, x, y):
        """How bright a point of the screen is, 0 to 255."""
        shot = subprocess.run(["import", "-display", self.display, "-window", "root", "-depth", "8", "gray:-"],
                              env={"PATH": "/usr/bin", "HOME": str(self.bench.home)}, check=True, capture_output=True).stdout
        return shot[y * 1000 + x]

    def on(self):
        """Where the white knob of the switch is. None: neither place (it is moving, or the page is not there)."""
        left, right = self.pixel(SWITCH[0] - 10, SWITCH[1]) > 250, self.pixel(SWITCH[0] + 10, SWITCH[1]) > 250
        return None if left == right else right

    def shot(self, path):
        subprocess.run(["import", "-display", self.display, "-window", "root", str(path)], env={"PATH": "/usr/bin", "HOME": str(self.bench.home)}, check=True)

    def click(self, x, y, times=1, gap=0.2):
        lib, tst = ctypes.CDLL("libX11.so.6"), ctypes.CDLL("libXtst.so.6")
        lib.XOpenDisplay.restype = ctypes.c_void_p
        d = ctypes.c_void_p(lib.XOpenDisplay(self.display.encode()))
        tst.XTestFakeMotionEvent(d, -1, x, y, 0)
        lib.XSync(d, 0)
        time.sleep(0.05)
        for _ in range(times):
            tst.XTestFakeButtonEvent(d, 1, 1, 0)
            tst.XTestFakeButtonEvent(d, 1, 0, 0)
            lib.XSync(d, 0)
            time.sleep(gap)
        lib.XCloseDisplay(d)


# ---- the cases. Each gets a computer of its own; PRIORITY, SETTINGS and TUNED are set in main().

ON = {"active": True, "manual": True, "profile": "power-saver", "tuned": "nizho-powersave", "holds": 1, "limited": True}
OFF = {"active": False, "manual": False, "profile": "balanced", "tuned": "nizho-balanced-battery", "holds": 0, "limited": False, "base": "balanced"}


def reached(b, want, seconds=8.0):
    """Waits for the state, then looks again a moment later: it has to stay."""
    ok = until(lambda: want.items() <= b.state().items(), seconds)
    time.sleep(0.7)
    now = b.state()
    assert ok and want.items() <= now.items(), "wanted %s\n   got %s\n%s" % (want, now, b.log("priority"))


def note(b):
    return b.get(OURS, OUR_PATH, "BatterySaverNote")


def logged(b, text):
    assert until(lambda: text in b.log("priority"), 3), "not in the log: %r\n%s" % (text, b.log("priority"))


def on_and_off(**how):
    def run(b):
        assert b.saver(True) == ""
        # The answer comes when it is on, not before.
        first = b.state()
        assert first["active"] and first["manual"] and first["profile"] == "power-saver", first
        # The kernel's late report costs the hold; it is taken again after two seconds. The rest never stops.
        reached(b, {k: v for k, v in ON.items() if k != "holds"})
        time.sleep((how.get("platform") or 0) / 1000 + 2.6)
        reached(b, ON)
        assert b.notices == 1, b.notices
        assert b.saver(False) == ""
        reached(b, OFF)
        time.sleep((how.get("platform") or 0) / 1000 + 0.5)
        reached(b, OFF)
        assert not (b.home / ".local/state/nizho/profile-before-saver").exists()
    run.how = how
    return run


def the_window(b):
    """A real click on the real page, as the person did it."""
    w = Window(b, SETTINGS)
    assert until(lambda: w.on() is False, 15), "the page did not come"
    time.sleep(0.5)
    w.click(*SWITCH)
    reached(b, ON)
    assert w.on() is True, "the saver is on, the switch does not show it"
    w.click(*SWITCH)
    reached(b, OFF)
    assert w.on() is False
    # Faster than GTK moves the knob (0.1 s) it leaves clicks out itself: the switch and the saver still agree.
    for times in (2, 3, 4):
        w.click(*SWITCH, times=times, gap=0.02)
        time.sleep(2)
        want = ON if w.on() else OFF
        reached(b, want)
        assert w.on() is want["active"]
    b.saver(False)
    reached(b, OFF)
    assert w.on() is False
    # Fast clicks, while tuned is still at work on the first: the last one counts.
    for times, want in ((2, OFF), (3, ON), (2, ON), (5, OFF)):
        w.click(*SWITCH, times=times)
        time.sleep(1.5)
        reached(b, want)
        assert w.on() is want["active"], "%d clicks" % times
    # Moved from elsewhere: the page follows.
    b.saver(True)
    reached(b, ON)
    assert w.on() is True
    b.set(PPD, PPD_PATH, "ActiveProfile", GLib.Variant("s", "performance"))
    reached(b, {"active": False, "manual": False, "profile": "performance", "base": "performance", "limited": False, "holds": 0})
    assert w.on() is False and note(b) == "other-profile"


def the_window_when_tuned_refuses(b):
    w = Window(b, SETTINGS)
    assert until(lambda: w.on() is False, 15), "the page did not come"
    time.sleep(0.5)
    b.refuse = True
    w.click(*SWITCH)
    assert until(lambda: note(b) == "no-profile")
    reached(b, OFF)
    assert w.on() is False
    logged(b, "the power saver profile could not be turned on")
    assert until(lambda: "battery saver was not turned on" in b.log("settings"), 3), b.log("settings")
    b.refuse = False
    w.click(*SWITCH)
    reached(b, ON)
    assert w.on() is True and note(b) == ""


def the_window_after_a_restart_of_the_service(b):
    w = Window(b, SETTINGS)
    assert until(lambda: w.on() is False, 15), "the page did not come"
    b.stop(b.priority, signal.SIGKILL)
    b.start_priority(PRIORITY)
    time.sleep(0.5)
    w.click(*SWITCH)
    reached(b, ON)
    assert w.on() is True


def slow_window(b):
    """tuned takes three seconds: the page waits for it."""
    w = Window(b, SETTINGS)
    assert until(lambda: w.on() is False, 15), "the page did not come"
    time.sleep(0.5)
    w.click(*SWITCH)
    reached(b, ON)
    assert until(lambda: w.on() is True, 2)


slow_window.how = {"reply": 3000, "signal": 3200}


def refused_on_the_charger(b):
    assert "only on battery" in b.saver(True)
    logged(b, "battery saver not turned on")
    reached(b, {"active": False, "manual": False, "holds": 0})
    b.say(OnBattery=True)
    assert b.saver(True) == ""
    reached(b, ON)


refused_on_the_charger.how = {"on_battery": False}


def by_itself_at_twenty(b):
    b.percent(21)
    reached(b, OFF)
    b.percent(20)
    reached(b, {**ON, "manual": False})
    b.percent(19)
    b.say(OnBattery=False)
    reached(b, {"active": False, "profile": "balanced", "tuned": "balanced", "holds": 0, "limited": False, "base": "balanced"})
    assert b.notices == 1


def by_itself_and_switched_off(b):
    b.percent(18)
    reached(b, {**ON, "manual": False})
    assert b.saver(False) == ""
    reached(b, OFF)
    assert note(b) == "switched-off"
    b.percent(12)
    time.sleep(1)
    reached(b, OFF)
    # It is not forgotten when the service starts anew.
    b.stop(b.priority)
    b.start_priority(PRIORITY)
    reached(b, OFF)
    b.say(OnBattery=False)
    reached(b, {"active": False, "holds": 0})
    assert note(b) == ""
    b.say(OnBattery=True)
    reached(b, {**ON, "manual": False})


def by_itself_and_the_kernel_is_late(b):
    b.percent(20)
    time.sleep(3.5)
    reached(b, {**ON, "manual": False})
    b.say(OnBattery=False)
    reached(b, {"active": False, "profile": "balanced", "holds": 0, "limited": False, "base": "balanced"})


by_itself_and_the_kernel_is_late.how = {"platform": 500}


def by_itself_and_another_profile_is_chosen(b):
    b.percent(15)
    reached(b, {**ON, "manual": False})
    b.set(PPD, PPD_PATH, "ActiveProfile", GLib.Variant("s", "balanced"))
    reached(b, OFF)
    assert note(b) == "other-profile"
    b.percent(14)
    time.sleep(1)
    reached(b, OFF)
    assert b.saver(True) == ""
    reached(b, ON)


def save_power_was_on_already(b):
    before = {"active": False, "profile": "power-saver", "base": "power-saver"}
    reached(b, before)
    assert b.saver(True) == ""
    reached(b, ON)
    assert b.saver(False) == ""
    reached(b, before)


save_power_was_on_already.how = {"base": "power-saver"}


def the_profiles_of_the_quick_settings(b):
    """What the menu does: one call to tuned-ppd. The kernel is late here too."""
    for name in ("performance", "power-saver", "balanced", "power-saver", "balanced"):
        b.set(PPD, PPD_PATH, "ActiveProfile", GLib.Variant("s", name))
        time.sleep(0.9)
        reached(b, {"active": False, "profile": name, "base": name, "holds": 0})


the_profiles_of_the_quick_settings.how = {"platform": 500}


def a_key_of_the_laptop_chooses(b):
    assert b.saver(True) == ""
    reached(b, ON)
    time.sleep(0.5)
    b.kernel_reports("performance")
    reached(b, {"active": False, "manual": False, "profile": "performance", "holds": 0, "limited": False})
    assert note(b) == "other-profile"


def a_key_while_tuned_is_slow(b):
    assert b.saver(True) == ""
    b.kernel_reports("balanced")
    reached(b, OFF, 15)


a_key_while_tuned_is_slow.how = {"reply": 2800, "signal": 3000}


def plugged_in_during_the_change(b):
    b.client.call("org.nizho.Priority", OUR_PATH, "org.freedesktop.DBus.Properties", "Set", GLib.Variant("(ssv)", (OURS, "BatterySaver", GLib.Variant("b", True))),
                  None, 0, 30000, None, None)
    time.sleep(0.4)
    b.say(OnBattery=False)
    time.sleep(2.5)
    reached(b, {"active": False, "manual": False, "profile": "balanced", "tuned": "balanced", "base": "balanced", "holds": 0, "limited": False})


plugged_in_during_the_change.how = {"reply": 1000, "signal": 1200, "platform": 1500}


def the_service_is_killed(b):
    assert b.saver(True) == ""
    time.sleep(3.2)
    reached(b, ON)
    b.stop(b.priority, signal.SIGKILL)
    assert until(lambda: b.client.call_sync(PPD, PPD_PATH, "org.freedesktop.DBus.Properties", "Get", GLib.Variant("(ss)", (PPD, "ActiveProfileHolds")), None, 0, 5000, None).unpack()[0] == [])
    b.start_priority(PRIORITY)
    reached(b, ON)
    assert b.saver(False) == ""
    reached(b, OFF)


the_service_is_killed.how = {"platform": 500}


def signed_out_with_the_saver_on(b):
    assert b.saver(True) == ""
    time.sleep(3.2)
    b.stop(b.priority)
    assert until(lambda: b.active == "nizho-balanced-battery" and (b.home / "etc/ppd_base_profile").read_text() == "balanced\n", 5), b.active
    assert b.caps.get(APP) != 500000


signed_out_with_the_saver_on.how = {"platform": 500}


def the_battery_ran_empty(b):
    """Killed with everything, started again on the charger: the earlier profile comes back."""
    assert b.saver(True) == ""
    time.sleep(3.2)
    b.stop(b.priority, signal.SIGKILL)
    b.stop(b.ppd, signal.SIGKILL)
    assert (b.home / "etc/ppd_base_profile").read_text() == "power-saver\n"
    shutil.rmtree(b.home / "run")
    (b.home / "run").mkdir()
    b.say(OnBattery=False)
    b.start_ppd()
    b.start_priority(PRIORITY)
    reached(b, {"active": False, "profile": "balanced", "base": "balanced"})


the_battery_ran_empty.how = {"platform": 500}


def tuned_ppd_starts_anew(b):
    assert b.saver(True) == ""
    reached(b, ON)
    b.stop(b.ppd, signal.SIGKILL)
    b.start_ppd()
    reached(b, ON)
    assert b.notices == 1
    assert b.saver(False) == ""
    reached(b, OFF)


def no_tuned_at_all(b):
    began = time.monotonic()
    assert "could not be turned on" in b.saver(True)
    assert time.monotonic() - began < 5
    assert note(b) == "no-profile" and not b.get(OURS, OUR_PATH, "Active") and not b.get(OURS, OUR_PATH, "BatterySaver")
    logged(b, "the power saver profile could not be turned on")
    assert b.caps.get(APP) != 500000 and b.notices == 0
    # On low battery the apps are slowed without it, and Settings can say so.
    b.percent(20)
    assert until(lambda: b.caps.get(APP) == 500000)
    assert b.get(OURS, OUR_PATH, "Active") and note(b) == "no-profile"
    b.say(OnBattery=False)
    assert until(lambda: b.caps.get(APP) != 500000 and not b.get(OURS, OUR_PATH, "Active"))


no_tuned_at_all.how = {"ppd": False}


def the_limits_are_refused(b):
    """The user's systemd says no: the saver is on with the profile alone, and does not ask without end."""
    assert b.saver(True) == ""
    reached(b, {**ON, "limited": False})
    time.sleep(1)
    assert b.asked < 5, b.asked
    assert b.saver(False) == ""
    reached(b, OFF)


the_limits_are_refused.how = {"no_limits": True}


def two_sessions(b):
    """Two people signed in, each with a service of their own; the kernel is late. The last one to turn it off ends it."""
    conf = b.home / "second.conf"
    conf.write_text(BUS % (b.home / "second"))
    b.procs.append(subprocess.Popen(["dbus-daemon", "--config-file=%s" % conf, "--nofork", "--nopidfile"], env={}))
    address = "unix:path=%s/second" % b.home
    assert until(lambda: connect(address))
    for d in ("home2", "run2"):
        (b.home / d).mkdir()
    b.run("second", str(PRIORITY), DBUS_SESSION_BUS_ADDRESS=address, HOME=str(b.home / "home2"), XDG_RUNTIME_DIR=str(b.home / "run2"))
    other = connect(address)

    def second(on):
        other.call_sync(OURS, OUR_PATH, "org.freedesktop.DBus.Properties", "Set", GLib.Variant("(ssv)", (OURS, "BatterySaver", GLib.Variant("b", on))), None, 0, 15000, None)

    def active():
        return other.call_sync(OURS, OUR_PATH, "org.freedesktop.DBus.Properties", "Get", GLib.Variant("(ss)", (OURS, "Active")), None, 0, 5000, None).unpack()[0]

    assert until(lambda: active() is False)
    assert b.saver(True) == ""
    second(True)
    time.sleep(3.5)
    reached(b, {**ON, "holds": 2})
    assert active()
    assert b.saver(False) == ""
    reached(b, {"active": False, "profile": "power-saver", "holds": 1})
    assert active()
    second(False)
    reached(b, {"active": False, "holds": 0, "profile": "balanced", "base": "balanced"})


two_sessions.how = {"platform": 500}

CASES = {f.__name__: f for f in (
    the_window, slow_window, the_window_when_tuned_refuses, the_window_after_a_restart_of_the_service, refused_on_the_charger, by_itself_at_twenty, by_itself_and_switched_off,
    by_itself_and_the_kernel_is_late, by_itself_and_another_profile_is_chosen, save_power_was_on_already, the_profiles_of_the_quick_settings,
    a_key_of_the_laptop_chooses, a_key_while_tuned_is_slow, plugged_in_during_the_change, the_service_is_killed, signed_out_with_the_saver_on,
    the_battery_ran_empty, tuned_ppd_starts_anew, no_tuned_at_all, the_limits_are_refused, two_sessions)}
for reply, report in ((0, 0), (300, 50), (300, 300), (0, 400), (3000, 100), (3000, 3300)):
    CASES["tuned_answers_%d_reports_%d" % (reply, report)] = on_and_off(reply=reply, signal=report)
for late in (20, 90, 150, 500, 2000, 3000):
    CASES["kernel_late_%d" % late] = on_and_off(platform=late)
CASES["kernel_before_the_answer"] = on_and_off(reply=1000, signal=1200, platform=500)


def main():
    global PRIORITY, SETTINGS
    PRIORITY, SETTINGS, tuned = (Path(a).resolve() for a in sys.argv[1:4])
    wanted = [n for n in CASES if not sys.argv[4:] or any(a in n for a in sys.argv[4:])]
    failed = 0
    for name in wanted:
        b = Bench(tuned, **getattr(CASES[name], "how", {}))
        try:
            b.start_priority(PRIORITY)
            CASES[name](b)
            print("ok   " + name, flush=True)
        except (AssertionError, GLib.Error) as e:
            failed += 1
            print("FAIL %s: %s" % (name, e), flush=True)
        finally:
            b.close()
    print("%d cases, %d failed" % (len(wanted), failed))
    sys.exit(1 if failed or not wanted else 0)


if __name__ == "__main__":
    main()
