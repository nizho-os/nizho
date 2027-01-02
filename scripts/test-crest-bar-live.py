#!/usr/bin/env python3
"""Crest at the top edge with a real Plasma panel, in a hidden KWin session of its own.

  cmake -S desktop/kwin-crest-edge -B EDGE -DNIZHO_TEST_HAND=ON && cmake --build EDGE
  cmake -S desktop/nizho-crest -B CREST -DCREST_TEST_HOOKS=ON -DCREST_SYSTEMD_RUN=/usr/bin/true \
        -DCREST_SYSTEMCTL=/usr/bin/true -DCREST_MENU_DIR=$PWD/desktop/plasma-quicksettings/contents/ui && cmake --build CREST
  scripts/test-crest-bar-live.py EDGE [CREST/nizho-crest DOTS/nizho-privacy-dots] [--pictures DIR | --only edge|keys|bar|crest]

With only EDGE it checks the plugin, with stand-ins for Crest and the dots. With the two programs it
also checks Meta+C, the line at rest (on the bar: who gets a click, a rest or a drag there), the push and the dots
at the top middle. What is captured comes from a
stand-in for pw-dump: no microphone, camera or screen is opened.

Needs kwin_wayland, plasmashell, kactivitymanagerd, qml6, dbus-daemon, gdbus and PyGObject; without
them it prints SKIP and leaves with 0 (the CI container has no KWin). The session is the one of
test-crest-live.py: its own home, runtime directory and bus, nothing on a real screen, and only what
it started is stopped. The pointer and the finger are a test-only KWin plugin (tests/hand.cpp).
Numbers and results are of this computer and its KWin, not of the image.
"""
import ast
import importlib.util
import json
import os
import re
import select
import shutil
import subprocess
import sys
import time
from pathlib import Path

HERE = Path(__file__).resolve().parent
ROOT = HERE.parent
_spec = importlib.util.spec_from_file_location("crest_live", HERE / "test-crest-live.py")
live = importlib.util.module_from_spec(_spec)
sys.dont_write_bytecode = True
_spec.loader.exec_module(live)
check = live.check

CREST = ("org.nizho.Crest", "/Crest")
DOTS = ("org.nizho.PrivacyIndicator", "/org/nizho/PrivacyIndicator")

# a window that can cover the bar: "max" fills the screen, "low" leaves the top 200 px free, "full" is full screen
WINDOW = """import QtQuick
import QtQuick.Window
Window {
    title: "cover"; visible: true; color: "#e4e6ea"; width: 800; height: 500
    flags: Qt.FramelessWindowHint   // a title bar would take the clicks at the top
    visibility: %s
    MouseArea { anchors.fill: parent; onClicked: (e) => console.warn("CLICK", e.x, e.y); onWheel: (e) => console.warn("WHEEL") }
}
"""
SHOW = {"max": "Window.Maximized", "low": "Window.Windowed", "full": "Window.FullScreen"}


def stand_in(name, path, props):
    """Owns a bus name with read-only properties, prints every call. Lines on stdin: {"prop": value} or {"quit": 1}."""
    from gi.repository import Gio, GLib
    if "/tmp/" not in os.environ.get("DBUS_SESSION_BUS_ADDRESS", ""):
        sys.exit("refusing: not a test bus")
    types = {bool: "b", list: "as", str: "s"}
    props = {k: v for k, v in props.items()}
    xml = "<node><interface name='%s'><method name='Push'><arg type='s'/></method><method name='SetCovered'><arg type='s'/><arg type='b'/></method>" \
          "<method name='BarChanged'><arg type='s'/><arg type='i'/></method>%s</interface></node>" % (
              name, "".join("<property name='%s' type='%s' access='read'/>" % (k, types[type(v)]) for k, v in props.items()))
    bus = Gio.bus_get_sync(Gio.BusType.SESSION, None)

    def call(_c, _s, _p, _i, method, params, inv):
        print(json.dumps([method] + list(params.unpack())), flush=True)
        inv.return_value(None)
    var = lambda k: GLib.Variant(types[type(props[k])], props[k])
    bus.register_object(path, Gio.DBusNodeInfo.new_for_xml(xml).interfaces[0], call, lambda *a: var(a[4]), None)
    Gio.bus_own_name_on_connection(bus, name, 0, lambda *a: print("ready", flush=True), lambda *a: None)

    def line(ch, _c):
        text = ch.readline()
        if not text:
            loop.quit()
            return False
        for k, v in json.loads(text).items():
            if k == "quit":
                loop.quit()
                return False
            props[k] = v
            bus.emit_signal(None, path, "org.freedesktop.DBus.Properties", "PropertiesChanged",
                            GLib.Variant("(sa{sv}as)", (name, {k: var(k)}, [])))
        return True
    loop = GLib.MainLoop()
    GLib.io_add_watch(GLib.IOChannel.unix_new(0), GLib.IO_IN | GLib.IO_HUP, line)
    loop.run()


def upower():
    """UPower on the test bus: a battery at 80 %, on battery. Lines on stdin: {"Percentage": 18} or {"OnBattery": false}."""
    from gi.repository import Gio, GLib
    if "/tmp/" not in os.environ.get("DBUS_SESSION_BUS_ADDRESS", ""):
        sys.exit("refusing: not a test bus")
    name, root = "org.freedesktop.UPower", "/org/freedesktop/UPower"
    parts = {root: (name, {"OnBattery": GLib.Variant("b", True)}),
             root + "/devices/DisplayDevice": (name + ".Device", {"IsPresent": GLib.Variant("b", True), "Type": GLib.Variant("u", 2),
                                                                  "State": GLib.Variant("u", 2), "Percentage": GLib.Variant("d", 80.0)})}
    bus = Gio.bus_get_sync(Gio.BusType.SESSION, None)
    for path, (iface, props) in parts.items():
        xml = "<node><interface name='%s'>%s</interface></node>" % (iface, "".join(
            "<property name='%s' type='%s' access='read'/>" % (k, v.get_type_string()) for k, v in props.items()))
        bus.register_object(path, Gio.DBusNodeInfo.new_for_xml(xml).interfaces[0], None, lambda _c, _s, p, _i, key: parts[p][1][key], None)
    Gio.bus_own_name_on_connection(bus, name, 0, lambda *a: print("ready", flush=True), lambda *a: None)

    def line(ch, _c):
        text = ch.readline()
        if not text:
            loop.quit()
            return False
        for k, v in json.loads(text).items():
            for path, (iface, props) in parts.items():
                if k in props:
                    props[k] = GLib.Variant(props[k].get_type_string(), v)
                    bus.emit_signal(None, path, "org.freedesktop.DBus.Properties", "PropertiesChanged", GLib.Variant("(sa{sv}as)", (iface, {k: props[k]}, [])))
        return True
    loop = GLib.MainLoop()
    GLib.io_add_watch(GLib.IOChannel.unix_new(0), GLib.IO_IN | GLib.IO_HUP, line)
    loop.run()


class Desk(live.Session):
    """KWin with our plugin, our script and the test hand, and a real plasmashell with one Nizho bar."""

    def __init__(self, edge, outputs=1, plugin=True, shortcuts=""):
        """shortcuts: what KDE has saved for this account's keys, from before this start"""
        def prepare(s):
            Path(s.env["XDG_CONFIG_HOME"], "kglobalshortcutsrc").write_text(shortcuts)
            plugins = os.path.join(s.home, "plugins/kwin/plugins")
            os.makedirs(plugins)
            for so in ["nizho-test-hand.so"] + (["nizho-crest-edge.so"] if plugin else []):
                shutil.copy(os.path.join(edge, so), plugins)
            s.env["QT_PLUGIN_PATH"] = os.path.join(s.home, "plugins")
            s.env["QT_LOGGING_RULES"] = "nizho.crestedge.info=true"
            s.env["QT_FORCE_STDERR_LOGGING"] = "1"   # else Qt writes to the journal, and out() stays empty
            share = s.env["XDG_DATA_HOME"]
            shutil.copytree(ROOT / "desktop/nizho-crest/kwin-script", share + "/kwin/scripts/nizho-crest-cover")
            shutil.copytree(ROOT / "desktop/plasma-statuspill", share + "/plasma/plasmoids/org.nizho.statuspill")
            # The helper of this tree: the one in /usr/libexec is only in the image.
            helper = shutil.copy(ROOT / "system/nizho-shell-run", self.home)
            choice = Path(share, "plasma/plasmoids/org.nizho.statuspill/contents/ui/BarChoice.qml")
            choice.write_text(choice.read_text().replace("/usr/libexec/nizho-shell-run", helper))
            motion = os.path.join(s.home, "qml/org/nizho/motion")
            shutil.copytree(ROOT / "desktop/nizho-motion", motion)
            shutil.copytree(ROOT / "desktop/plasma-dot-common", os.path.join(s.home, "qml/org/nizho/dot"))   # the pill's marks
            s.env["QML_IMPORT_PATH"] = os.path.join(s.home, "qml")
        super().__init__(outputs, prepare)
        self.outs = {}
        self.spawn("kactivitymanagerd", "/usr/lib/kactivitymanagerd" if os.path.exists("/usr/lib/kactivitymanagerd") else "/usr/libexec/kactivitymanagerd")
        time.sleep(1)

    def spawn(self, name, *cmd, **kw):
        log = open(os.path.join(self.home, name + ".out"), "w")
        p = subprocess.Popen(list(cmd), env=self.env, stdout=log, stderr=log, **kw)
        self.procs.append(p)
        self.outs[name] = log.name
        return p

    def out(self, name):
        return Path(self.outs[name]).read_text(errors="replace")

    def stand(self, who, **props):
        p = self.spawn(who[0], sys.executable, __file__, "--stand-in", who[0], who[1], json.dumps(props), stdin=subprocess.PIPE, text=True)
        self.until(lambda: "ready" in self.out(who[0]), 5)
        return p

    def calls(self, who, method=None):
        got = [json.loads(x) for x in self.out(who[0]).splitlines() if x.startswith("[")]
        return [c for c in got if method is None or c[0] == method]

    def until(self, what, seconds=5):
        end = time.monotonic() + seconds
        while time.monotonic() < end:
            got = what()
            if got:
                return got
            time.sleep(0.05)
        return what()

    def hand(self, method, *args):
        # "--": a number below zero is no option
        cmd = ["gdbus", "call", "--session", "--dest", "org.nizho.TestHand", "--object-path", "/Hand", "--method", "org.nizho.TestHand." + method, "--"]
        r = subprocess.run(cmd + [str(a) for a in args], env=self.env, capture_output=True, text=True, timeout=10)
        if r.returncode:
            raise RuntimeError("test hand: " + r.stderr.strip())
        return r.stdout.strip()

    def lines(self, method):
        text = self.hand(method)
        return ast.literal_eval(re.sub(r"@as ", "", text))[0] if text.startswith("(") else []

    def bars(self):
        """{output: (top, height, hidden?, has a reveal edge?)}"""
        out = {}
        for line in self.lines("Bars"):
            name, top, height, hidden, edge = line.split()
            out[name] = (float(top), float(height), hidden == "hidden", edge == "edge")
        return out

    def hidden(self, name="Virtual-0"):
        return self.bars().get(name, (0, 0, None, None))[2:]

    def plasma(self, hiding, screens=1, pill=True):
        self.spawn("plasmashell", "plasmashell", "--no-respawn")
        self.until(lambda: "PlasmaShell" in self.gdbus("org.kde.plasmashell", "/PlasmaShell", "org.freedesktop.DBus.Introspectable.Introspect"), 40)
        time.sleep(3)
        return self.script("panels().forEach(function(p){p.remove()});"
                           + "".join("var b=new Panel;b.screen=%d;b.location='top';b.height=36;b.floating=false;b.hiding='%s';%s"
                                     % (n, hiding, "b.addWidget('org.nizho.statuspill');" if pill else "b.addWidget('org.kde.plasma.panelspacer');")
                                     for n in range(screens)) + "print(panels().length)")

    def script(self, js):
        return self.gdbus("org.kde.plasmashell", "/PlasmaShell", "org.kde.PlasmaShell.evaluateScript", js)

    def window(self, how):
        path = os.path.join(self.home, "w-%s.qml" % how)
        Path(path).write_text(WINDOW % SHOW[how])
        return self.spawn("w-" + how, shutil.which("qml6") or shutil.which("qml"), path)

    def stop(self, p):
        p.terminate()
        p.wait(timeout=5)

    def click(self, x, y):
        self.hand("Move", x, y)
        self.hand("Button", "true")
        self.hand("Button", "false")

    def count(self, ev, **what):
        return len([e for e in self.events() if e["ev"] == ev and all(e.get(k) == v for k, v in what.items())])

    def push(self, x=960, y=0, hold=0.45):
        self.hand("Move", x, y + 300)
        self.hand("Move", x, y)
        end = time.monotonic() + hold
        while time.monotonic() < end - 0.03:   # a mouse that is pushed goes on moving; KWin's own edge waits for that
            self.hand("Move", x + 1, y)
            self.hand("Move", x, y)
        time.sleep(max(0, end - time.monotonic()))
        self.hand("Move", x, y + 300)
        time.sleep(0.15)


def seen(x, y):
    """A place in the drawing of the open panel (920 x 352), on these screens of 1920 px, where it is 11/12 of that."""
    return 960 + (x - 460) * 11 / 12, y * 11 / 12


def edge_checks(edge):
    """The proof of the plugin: a hidden Plasma panel, with stand-ins for Crest and the dots."""
    s = Desk(edge)
    try:
        s.plasma("dodgewindows")
        time.sleep(1)
        check(s.hidden() == (False, False), "nothing covers the bar's place: the bar is shown (%s)" % s.bars())
        w = s.window("max")
        check(bool(s.until(lambda: s.hidden() == (True, True))), "a window covers its place, no Crest on the bus: hidden, with Plasma's reveal edge (%s)" % s.bars())
        s.push()
        check(bool(s.until(lambda: not s.hidden()[0], 1)), "the push brings the bar back, as Plasma has it")
        check(bool(s.until(lambda: s.hidden() == (True, True), 6)), "and it hides again")

        crest = s.stand(CREST, TakesPush=False)
        dots = s.stand(DOTS, Bars=["Virtual-0"])
        time.sleep(0.5)
        check(s.hidden() == (True, True), "Crest says it takes no pushes: the reveal edge stays")
        s.push()
        check(s.until(lambda: not s.hidden()[0], 1) and not s.calls(CREST, "Push"), "the push brings the bar and Crest hears nothing")
        s.until(lambda: s.hidden() == (True, True), 6)

        live.send(crest, TakesPush=True)
        check(bool(s.until(lambda: s.hidden() == (True, False), 2)), "Crest takes pushes: the reveal edge is gone and the bar stays hidden (%s)" % s.bars())
        time.sleep(1)
        check(s.hidden() == (True, False), "still so a second later")
        s.push()
        time.sleep(0.5)
        check(s.calls(CREST, "Push") == [["Push", "Virtual-0"]] and s.hidden()[0], "the push goes to Crest once and the bar stays hidden (%s, %s)" % (s.calls(CREST), s.bars()))
        s.hand("Move", 300, 300)
        s.hand("Move", 300, 0)
        time.sleep(0.5)
        check(len(s.calls(CREST, "Push")) == 1 and s.hidden()[0], "a push away from the middle does nothing")

        # Plasma asks for the edge again by itself (a status change of the panel, a new size)
        s.script("panels()[0].height=52")
        time.sleep(0.8)
        s.push()
        check(len(s.calls(CREST, "Push")) == 2 and s.hidden()[0], "the bar's height changes while it is hidden: the push is still Crest's (%s)" % s.bars())
        s.script("panels()[0].height=36")

        # it hides again and again
        for _ in range(3):
            s.stop(w)
            s.until(lambda: not s.hidden()[0])
            back = s.bars()
            w = s.window("max")
            s.until(lambda: s.hidden()[0])
        check(not back["Virtual-0"][2] and bool(s.until(lambda: s.hidden() == (True, False), 2)),
              "the window goes and the bar is back by itself; a new window hides it, and the edge is taken again")

        # what is not a push
        n = len(s.calls(CREST, "Push"))
        s.push(hold=0.06)
        s.hand("Move", 960, 300)
        s.hand("Button", "true")
        s.hand("Move", 960, 0)
        time.sleep(0.5)
        s.hand("Button", "false")
        time.sleep(0.4)
        s.hand("Move", 960, 300)
        s.hand("Move", 960, 0)
        s.hand("Wheel")
        time.sleep(0.4)
        s.hand("Move", 960, 300)
        check(len(s.calls(CREST, "Push")) == n and s.hidden()[0], "a touch of 60 ms, a held button and the wheel at the edge: no push")

        # a finger: Plasma's own swipe still brings the bar
        s.hand("Swipe", 960, 0, 300)
        check(bool(s.until(lambda: not s.hidden()[0], 1)), "a finger's swipe from the edge brings the bar back")
        s.push(300)   # the pointer went: Plasma hides it when it leaves
        s.hand("Move", 960, 20)
        s.hand("Move", 960, 400)
        check(bool(s.until(lambda: s.hidden() == (True, False), 6)), "and it hides again, without the edge (%s)" % s.bars())

        # full screen
        f = s.window("full")
        time.sleep(1.5)
        s.push()
        check(len(s.calls(CREST, "Push")) == n, "no push while a window fills the screen")
        s.stop(f)
        time.sleep(1)

        # everything the plugin needs may go away: each time Plasma's edge is back at once
        live.send(dots, Bars=[])
        check(bool(s.until(lambda: s.hidden() == (True, True), 2)), "the dots do not know that bar: the reveal edge is back")
        live.send(dots, Bars=["Virtual-0"])
        s.until(lambda: s.hidden() == (True, False), 2)
        s.stop(dots)
        check(bool(s.until(lambda: s.hidden() == (True, True), 2)), "the dots are gone: the reveal edge is back")
        s.push()
        check(bool(s.until(lambda: not s.hidden()[0], 1)) and len(s.calls(CREST, "Push")) == n, "and the push brings the bar, not Crest (%s, %d)" % (s.bars(), len(s.calls(CREST, "Push")) - n))
        dots = s.stand(DOTS, Bars=["Virtual-0"])
        check(bool(s.until(lambda: s.hidden() == (True, False), 6)), "the dots are back: Crest's again")
        crest.kill()
        check(bool(s.until(lambda: s.hidden() == (True, True), 2)), "Crest is killed: the reveal edge is back")
        s.push()
        check(bool(s.until(lambda: not s.hidden()[0], 1)), "and the push brings the bar")
        crest = s.stand(CREST, TakesPush=True)
        check(bool(s.until(lambda: s.hidden() == (True, False), 6)), "Crest is back: taken again")
        s.gdbus("org.kde.KWin", "/Plugins", "org.kde.KWin.Plugins.UnloadPlugin", "nizho-crest-edge")
        check(bool(s.until(lambda: s.hidden() == (True, True), 2)), "the plugin is unloaded: the reveal edge is back")
        s.push()
        check(bool(s.until(lambda: not s.hidden()[0], 1)), "and the push brings the bar")
        check(s.procs[1].poll() is None, "KWin is still the one that was started")

        # a panel of the user's beside it, and a panel without the pill, are left alone
        s.gdbus("org.kde.KWin", "/Plugins", "org.kde.KWin.Plugins.LoadPlugin", "nizho-crest-edge")
        check(bool(s.until(lambda: s.hidden() == (True, False), 6)), "loaded again: taken again")
        s.script("var b=new Panel;b.screen=0;b.location='top';b.height=30;b.hiding='autohide';b.addWidget('org.kde.plasma.panelspacer')")
        s.until(lambda: len(s.lines("Bars")) == 2)
        check(bool(s.until(lambda: all(x.endswith("hidden edge") for x in s.lines("Bars")), 6)), "a second panel at the top edge: both keep their reveal edge (%s)" % s.lines("Bars"))
    finally:
        keep(s)
        s.close()

    # ---- the plugin is missing (a new KWin): plain Plasma ----
    s = Desk(edge, plugin=False)
    try:
        s.plasma("dodgewindows")
        s.stand(CREST, TakesPush=True)
        s.stand(DOTS, Bars=["Virtual-0"])
        s.window("max")
        check(bool(s.until(lambda: s.hidden() == (True, True))), "no plugin, Crest would take pushes: the bar hides with its reveal edge")
        s.push()
        check(bool(s.until(lambda: not s.hidden()[0], 1)), "and the push brings the bar back")
    finally:
        s.close()


# ---- the real Crest and the real dots ----
# Like the real one: the graph once, or with --monitor all of it and then every object that changes, until its caller ends.
PW_DUMP = """#!/bin/sh
[ "$1" = --monitor ] || exec cat "$HOME/graph.json"
exec tail --pid=$PPID -n +1 -f "$HOME/changes"
"""


def capture(s, *kinds):
    """The programs that capture from now on, as `pw-dump` would tell: any of "microphone", "camera", "screen"."""
    graph = []
    for i, kind in enumerate(kinds):
        source = {"microphone": {"media.class": "Audio/Source"}, "camera": {"media.class": "Video/Source", "media.role": "Camera"},
                  "screen": {"media.class": "Stream/Output/Video"}}[kind]
        stream = {"media.class": "Stream/Input/" + ("Audio" if kind == "microphone" else "Video"), "application.name": "test"}
        n = 10 * (i + 1)
        graph += [{"id": n, "type": "PipeWire:Interface:Node", "info": {"props": source}},
                  {"id": n + 1, "type": "PipeWire:Interface:Node", "info": {"props": stream}},
                  {"id": n + 2, "type": "PipeWire:Interface:Link", "info": {"state": "active", "output-node-id": n, "input-node-id": n + 1}}]
    new, now = Path(s.home, "graph.new"), Path(s.home, "graph.json")
    ids = {o["id"] for o in graph}
    gone = [{"id": o["id"], "info": None} for o in (json.loads(now.read_text()) if now.exists() else []) if o["id"] not in ids]
    new.write_text(json.dumps(graph))
    os.rename(new, now)
    with open(os.path.join(s.home, "changes"), "a") as f:
        f.write(json.dumps(gone + graph, indent=2) + "\n")


def start_dots(s, binary):
    tools = os.path.join(s.home, "bin")
    os.makedirs(tools, exist_ok=True)
    Path(tools, "pw-dump").write_text(PW_DUMP)
    os.chmod(os.path.join(tools, "pw-dump"), 0o755)
    s.env["PATH"] = tools + ":" + s.env["PATH"].removeprefix(tools + ":")
    capture(s)
    return s.spawn("dots", binary)


def rest(s, value):
    """What the person chose; None takes the file away."""
    path = os.path.join(s.env.get("XDG_CONFIG_HOME", s.home + "/.config"), "nizhocrestrc")
    if value is None:
        os.unlink(path)
    else:
        Path(path + ".new").write_text("[General]\nRest=%s\n" % value)
        os.rename(path + ".new", path)


def windows(s, which, shown=True):
    """{(x, y, w, h)} of the windows of LINE, TAB or PLATE"""
    program, heights = which
    out = set()
    for line in s.lines("Windows"):
        f = line.split("|")
        if f[1] == program and float(f[5]) in heights and (f[7] != "0" or not shown):
            out.add(tuple(float(v) for v in f[2:6]))
    return out


def prop(s, who, name):
    text = s.gdbus(who[0], who[1], "org.freedesktop.DBus.Properties.Get", who[0], name)
    m = re.search(r"<(.*)>", text)
    return ast.literal_eval({"true": "True", "false": "False"}.get(m[1], m[1].replace("@as ", ""))) if m else None


def shot(s, to):
    subprocess.run(["spectacle", "-b", "-n", "-f", "-o", to], env=s.env, capture_output=True, timeout=20)


def refused(s, who, method, *args):
    r = subprocess.run(["gdbus", "call", "--session", "--dest", who[0], "--object-path", who[1], "--method", who[0] + "." + method, *args],
                       env=s.env, capture_output=True, text=True, timeout=10)
    if "AccessDenied" not in r.stderr:
        print("      %s %s: %s%s" % (method, args, r.stdout.strip(), r.stderr.strip()))
        return False
    return True


# the three layer surfaces: their program (KWin gives no title for them) and height
LINE, TAB, PLATE = ("nizho-crest", range(1, 9)), ("nizho-crest", range(9, 500)), ("nizho-privacy-d", range(16, 17))


def last(s, ev):
    got = [e for e in s.events() if e["ev"] == ev]
    return got[-1] if got else None


def crest_checks(edge, crest, dots):
    s = Desk(edge)
    try:
        start_dots(s, dots)
        s.plasma("dodgewindows")
        s.start_crest(crest)
        check(bool(s.until(lambda: prop(s, DOTS, "Bars") == ["Virtual-0"], 8)), "the dots know the bar of this screen (%s)" % prop(s, DOTS, "Bars"))

        # ---- nobody chose anything ----
        w = s.window("max")
        check(bool(s.until(lambda: s.hidden() == (True, False))), "no choice made: the bar hides and its edge is Crest's (%s)" % s.bars())
        s.push()
        check(bool(s.until(lambda: live.tab_shown(s), 1)) and s.hidden()[0], "the push brings Crest's tab, the bar stays hidden")
        s.hand("Move", 200, 800)
        s.until(lambda: not live.tab_shown(s), 6)
        p = live.player(s, "one", length=200000000, status="Playing")
        check(bool(s.until(lambda: live.tab_shown(s), 5)), "something plays: the tab is there by itself")
        time.sleep(0.6)
        check(not windows(s, LINE, shown=False) and not last(s, "line") and s.hidden() == (True, False) and prop(s, CREST, "TakesPush") is True,
              "no line window was ever made, and the edge of the hidden bar is Crest's")
        s.push()
        check(bool(s.until(lambda: last(s, "push"), 1)) and s.hidden()[0] and live.tab_shown(s), "the push opens Crest, the bar stays hidden")
        s.hand("Move", 200, 800)
        s.stop(w)
        s.until(lambda: not s.hidden()[0])

        # ---- always, the bar shown ----
        s.hand("Move", 200, 800)
        rest(s, "always")
        check(bool(s.until(lambda: windows(s, LINE) == {(858.0, 32.0, 204.0, 8.0)}, 3)), "always: the line lies on the bar's lower edge (%s)" % windows(s, LINE))
        # both show the same line for a tenth of a second, then the tab's window goes
        check(bool(s.until(lambda: not live.tab_shown(s), 1)) and prop(s, CREST, "TakesPush") is True, "the tab went up, and a push would open it")
        s.push()
        check(bool(s.until(lambda: {g[1] for g in windows(s, TAB)} == {36.0}, 2)) and not s.hidden()[0], "a push with the bar shown: the tab comes down below the bar (%s)" % windows(s, TAB))
        s.hand("Move", 200, 800)
        s.until(lambda: windows(s, LINE), 7)
        w = s.window("max")
        check(bool(s.until(lambda: windows(s, LINE) == {(858.0, 0.0, 204.0, 8.0)} and s.hidden() == (True, False), 6)),
              "a window covers the bar: the line is at the very top and the reveal edge is gone (%s, %s)" % (windows(s, LINE), s.bars()))

        # ---- the push ----
        s.push()
        check(bool(s.until(lambda: live.tab_shown(s), 1)) and s.hidden()[0], "the push brings the tab, the bar stays hidden")
        n = s.until(lambda: windows(s, TAB), 2)
        check(bool(n) and {g[1] for g in n} == {0.0} and not windows(s, LINE), "the tab hangs from the top edge and the line is gone (%s)" % n)
        check(bool(s.until(lambda: not live.tab_shown(s) and windows(s, LINE), 1.5)), "the pointer has left it: it goes back to the line")
        # pushed and away at once, before the tab has met the pointer
        s.test("Push", "Virtual-0")
        time.sleep(2)
        check(live.tab_shown(s) and not windows(s, LINE), "nobody touches it: two seconds later it is still there")
        check(bool(s.until(lambda: not live.tab_shown(s) and windows(s, LINE), 4)), "and then it goes back by itself")
        s.push()
        s.hand("Move", 960, 12)
        check(bool(s.until(s.panel_open, 2)), "with the pointer held on it, the panel opens")
        s.hand("Move", 200, 800)
        check(bool(s.until(lambda: not live.tab_shown(s), 2)), "the pointer leaves: it goes back")
        s.push()
        s.hand("Move", 960, 12)
        s.hand("Button", "true")
        s.hand("Button", "false")
        check(bool(s.until(s.panel_open, 2)), "a click on it opens the panel")
        s.hand("Move", 200, 800)
        s.hand("Button", "true")
        s.hand("Button", "false")
        s.until(lambda: not s.panel_open(), 3)
        s.test("Toggle") if s.panel_open() else None
        check(bool(s.until(lambda: not live.tab_shown(s) and windows(s, LINE), 6)), "the panel closes: nothing but the line is left")
        # the gear: 44 px from the right wall, 313 down (the bar is hidden, so the panel hangs from the top edge)
        s.toggle_and_settle()
        s.hand("Move", *seen(920 - 44, 313))
        s.hand("Button", "true")
        s.hand("Button", "false")
        check(bool(s.until(lambda: last(s, "open"), 2)) and last(s, "open").get("what") == "settings" and last(s, "open").get("known")
              and bool(s.until(lambda: not s.panel_open(), 2)), "a click on the gear asks for Settings and the panel closes")
        s.hand("Move", 200, 800)
        s.until(lambda: not live.tab_shown(s) and windows(s, LINE), 6)
        # the timer: its icon in the strip, wherever that is, then "15", the second length. It goes on until the end of this test.
        def timer():
            try:
                return json.loads(Path(s.rt, "nizho-crest", "timer.json").read_text())
            except (OSError, ValueError):
                return {}
        s.toggle_and_settle()
        for x, y in (seen(44 + 48 * re.findall(r'{ id: "(\w+)"', (ROOT / "desktop/nizho-crest/qml/looks/nizho/pages.js").read_text()).index("timer"), 313), seen(582 + 62 + 26, 66)):
            s.hand("Move", x, y)
            s.hand("Button", "true")
            s.hand("Button", "false")
            time.sleep(1)
        check(timer().get("length") == 900 and 890 < timer()["end"] / 1000 - time.time() <= 900, "two clicks set the timer to 15 minutes (%s)" % timer())
        ends = timer().get("end")
        # the line of the song on Home: 437 px from the left wall, 212 wide, 147 down; the player's own words for what it was asked
        def asked(p):
            said = select.select([p.stdout], [], [], 2)[0]
            return os.read(p.stdout.fileno(), 4096).decode().split() if said else []
        s.stop(p)      # it plays, so Crest would show it and not a paused one
        for odd in (False, True):
            song = live.player(s, "seek%d" % odd, length=212000000, status="Paused", oddtrack=odd)
            time.sleep(1)
            s.hand("Move", *seen(44, 313))
            s.hand("Button", "true")
            s.hand("Button", "false")
            time.sleep(1)
            s.hand("Move", *seen(437 + 40, 147))
            s.hand("Button", "true")
            s.hand("Move", *seen(437 + 90, 150))
            s.hand("Move", *seen(437 + 60, 150))
            time.sleep(0.3)
            early = select.select([song.stdout], [], [], 0)[0]
            s.hand("Button", "false")
            want = ["Seek", "-46000000"] if odd else ["SetPosition", "/track/1", "60000000"]
            got = asked(song)
            check(not early and len(got) == len(want) and got[:-1] == want[:-1] and abs(int(got[-1]) - int(want[-1])) <= 1500000 and not asked(song),
                  "the song's knob, dragged and let go: the player is asked once, at the end (%s, wanted %s)" % (" ".join(got), " ".join(want)))
            song.kill()
            time.sleep(0.5)
        p = live.player(s, "one", length=200000000, status="Playing")
        s.test("Toggle")
        s.hand("Move", 200, 800)
        s.until(lambda: not live.tab_shown(s) and windows(s, LINE), 6)

        # ---- fifty throws at the edge, as a mouse sends them ----
        n = len([e for e in s.events() if e["ev"] == "push"])
        for i in range(50):
            s.hand("Move", 860 + 4 * i, 260)
            s.hand("Throw", 0, -45, 8)
            time.sleep(0.36)
            s.hand("Move", 200, 600)
        got = len([e for e in s.events() if e["ev"] == "push"]) - n
        check(got == 50 and s.hidden()[0], "50 throws against the edge: %d came to Crest, the bar did not come" % got)
        s.until(lambda: not live.tab_shown(s) and windows(s, LINE), 7)

        # ---- it takes no input ----
        n = s.out("w-max").count("CLICK")
        for y in (0, 1, 2, 3):
            s.hand("Move", 960, y)
            s.hand("Button", "true")
            s.hand("Button", "false")
        time.sleep(0.3)
        check(s.out("w-max").count("CLICK") - n == 4, "clicks at the top four rows reach the window below the line (%d of 4)" % (s.out("w-max").count("CLICK") - n))
        s.hand("Move", 200, 600)
        time.sleep(4.5)

        # ---- what it costs ----
        def cost(seconds):
            n, c = len([e for e in s.events() if e["ev"] == "lineFrame"]), live.cpu_ms(s.crest.pid)
            time.sleep(seconds)
            return len([e for e in s.events() if e["ev"] == "lineFrame"]) - n, live.cpu_ms(s.crest.pid) - c
        frames, ms = cost(10)
        check(5 <= frames <= 11, "music plays: %d frames in 10 s, %.0f ms of processor time" % (frames, ms))
        live.send(p, set={"status": "Paused"})
        time.sleep(1)
        frames, ms = cost(10)
        check(frames == 0 and ms <= 20, "paused: %d frames in 10 s, %.0f ms" % (frames, ms))
        live.send(p, set={"status": "Playing"})

        # ---- dots ----
        capture(s, "microphone")
        check(bool(s.until(lambda: prop(s, DOTS, "Middle") == ["Virtual-0"] and windows(s, PLATE) == {(934.0, 0.0, 52.0, 16.0)}, 4)),
              "the microphone is in use and the bar is hidden: the dot is at the top middle (%s)" % windows(s, PLATE))
        check(bool(s.until(lambda: not windows(s, LINE), 2)), "and the line makes way for it")
        s.push()
        check(bool(s.until(lambda: prop(s, CREST, "Out") == ["Virtual-0"], 2)) and windows(s, PLATE), "the tab is out and the dot lies on it")
        s.until(lambda: not live.tab_shown(s), 6)
        s.stop(w)
        check(bool(s.until(lambda: not windows(s, PLATE) and prop(s, DOTS, "Middle") == [] and windows(s, LINE), 4)),
              "the bar is back: the dot is in the bar again, the line on its edge")
        w = s.window("max")
        check(bool(s.until(lambda: windows(s, PLATE), 5)), "hidden again: at the top middle again")
        capture(s, "microphone", "camera", "screen")
        check(bool(s.until(lambda: windows(s, PLATE) == {(920.0, 0.0, 80.0, 16.0)}, 4)), "three kinds: three dots (%s)" % windows(s, PLATE))
        capture(s)
        check(bool(s.until(lambda: not windows(s, PLATE) and windows(s, LINE), 4)), "nothing is captured: the line is back")
        told = json.loads(prop(s, DOTS, "History") or "{}")
        uses = sorted((u["kind"], u["to"] >= u["from"] > 0) for u in told.get("uses", []))
        check(uses == [("camera", True), ("microphone", True), ("screen", True)] and 0 < told["since"] <= min(u["from"] for u in told["uses"]) and told["unchecked"] == [],
              "the dots still know who captured what and when (%s)" % told)

        # ---- full screen ----
        f = s.window("full")
        check(bool(s.until(lambda: not windows(s, LINE), 3)), "a window fills the screen: no line")
        capture(s, "camera")
        check(bool(s.until(lambda: windows(s, PLATE), 4)), "but the dot is there")
        n = len([e for e in s.events() if e["ev"] == "push"])
        s.push()
        check(len([e for e in s.events() if e["ev"] == "push"]) == n, "and a push does nothing")
        capture(s)
        s.stop(f)
        check(bool(s.until(lambda: windows(s, LINE), 4)), "it closes: the line is back")

        # ---- meeting mode ----
        live.send(p, own="org.nizho.Meeting1")
        check(bool(s.until(lambda: not windows(s, LINE) and s.hidden() == (True, True), 3)), "meeting mode: no line, and the push is Plasma's")
        live.send(p, release="org.nizho.Meeting1")
        check(bool(s.until(lambda: windows(s, LINE) and s.hidden() == (True, False), 3)), "it ends: as before")

        # ---- nothing plays ----
        p.kill()
        time.sleep(1.5)
        check(windows(s, LINE) and prop(s, CREST, "TakesPush") is True and s.hidden() == (True, False), "nothing plays: the line stays, and the push is still Crest's")
        s.push()
        check(bool(s.until(lambda: live.tab_shown(s) and {g[1] for g in windows(s, TAB)} == {0.0}, 1)) and s.hidden()[0], "the push brings the tab with the time, the bar stays hidden")
        check(bool(s.until(lambda: not live.tab_shown(s) and windows(s, LINE), 6)), "and it goes back to the line")
        q = live.player(s, "late", length=200000000, status="Paused")
        time.sleep(0.5)
        s.push()
        s.hand("Move", 960, 12)
        time.sleep(0.6)
        live.send(q, set={"status": "Playing"})
        time.sleep(0.5)
        q.kill()
        time.sleep(1)
        check(live.tab_shown(s), "music that starts and ends in the meantime does not take the tab with the time away")
        s.hand("Button", "true")
        s.hand("Button", "false")
        check(bool(s.until(s.panel_open, 2)), "a click on it opens the panel")
        # ---- the bar comes back and goes again with the button in the panel ----
        hiding = lambda: s.script("panels().forEach(function(p){if(p.location=='top')print(p.hiding)})")
        time.sleep(1)
        s.hand("Move", *seen(788, 315))
        s.hand("Button", "true")
        s.hand("Button", "false")
        check(bool(s.until(lambda: not s.hidden()[0] and "none" in hiding(), 3)), "Show top bar: the bar is there and stays (%s, %s)" % (s.hidden(), hiding()))
        time.sleep(0.6)
        s.hand("Move", seen(788, 315)[0], seen(788, 315)[1] + 36)
        s.hand("Button", "true")
        s.hand("Button", "false")
        check(bool(s.until(lambda: s.hidden()[0] and "dodgewindows" in hiding(), 5)), "Hide top bar: it hides the way it did before (%s, %s)" % (s.hidden(), hiding()))
        s.test("Toggle") if s.panel_open() else None
        s.hand("Move", 200, 600)
        check(bool(s.until(lambda: not live.tab_shown(s) and windows(s, LINE) and s.hidden() == (True, False), 8)), "the panel closes: the line, and the edge without Plasma's reveal")
        time.sleep(1)
        frames, ms = cost(10)
        check(frames == 0 and ms <= 20, "at rest: %d frames in 10 s, %.0f ms" % (frames, ms))

        # nothing is drawn at rest, so a new place must be sent by itself
        s.stop(w)
        s.until(lambda: s.hidden() == (False, False), 5)
        for h in (52, 36, 44, 36):
            s.script("panels().forEach(function(p){p.height=%d})" % h)
            check(bool(s.until(lambda: windows(s, LINE) == {(858.0, h - 4.0, 204.0, 8.0)} and s.bars()["Virtual-0"][1] == h, 3)), "the bar is %d high now: the line is on its edge (%s, %s)" % (h, windows(s, LINE), s.bars()))
        w = s.window("max")
        s.until(lambda: s.hidden()[0], 6)

        # ---- back to the default, and what an odd file does ----
        p = live.player(s, "two", length=200000000, status="Playing")
        time.sleep(1.5)
        rest(s, "something")
        check(bool(s.until(lambda: not windows(s, LINE, shown=False) and live.tab_shown(s) and s.hidden() == (True, False), 3)),
              "an unknown word: as if nothing was chosen, with music the tab, no line window")
        rest(s, "always")
        check(bool(s.until(lambda: windows(s, LINE) and s.hidden() == (True, False), 3)), "always again")
        rest(s, None)
        check(bool(s.until(lambda: not windows(s, LINE, shown=False) and live.tab_shown(s) and s.hidden() == (True, False), 3)), "the file is gone: the default")
        rest(s, "always")
        check(bool(s.until(lambda: windows(s, LINE), 3)), "a new file is seen too")

        # ---- a crash of either program ----
        s.until(lambda: s.hidden() == (True, False), 3)
        s.crest.kill()
        check(bool(s.until(lambda: s.hidden() == (True, True), 2)), "Crest is killed: the push is Plasma's")
        s.start_crest(crest)
        check(bool(s.until(lambda: windows(s, LINE) == {(858.0, 0.0, 204.0, 8.0)} and s.hidden() == (True, False), 8)), "started again: it knows the bar is hidden (%s)" % windows(s, LINE))
        time.sleep(1)
        check(ends and timer().get("end") == ends, "and it still has the timer (%s)" % timer())
        warn = [e for e in s.events() if e["ev"] in ("qt-warning", "qt-error", "qml-error")]
        check(not warn, "no Qt or QML warnings (%s)" % (warn[0] if warn else "none"))

        # ---- only KWin may say it: Crest as the desktop starts it, without --test-hooks ----
        s.stop_crest()
        s.until(lambda: not windows(s, LINE), 3)
        s.crest = s.spawn("crest-plain", crest, "--idle", "hidden")
        check(bool(s.until(lambda: windows(s, LINE) == {(858.0, 0.0, 204.0, 8.0)} and s.hidden() == (True, False), 8)), "KWin's own word is taken: the line is at the top")
        check(all([refused(s, who, m, *a) for who, m, a in (
            (CREST, "Push", ["Virtual-0"]), (CREST, "BarChanged", ["Virtual-0", "36"]), (CREST, "SetCovered", ["Virtual-0", "true"]), (CREST, "Rest", ["Virtual-0", "true"]),
            (DOTS, "BarChanged", ["Virtual-0", "36"]), (DOTS, "SetCovered", ["Virtual-0", "true"]))]), "another program may not push, move the bar or cover")
        time.sleep(0.5)
        check(windows(s, LINE) == {(858.0, 0.0, 204.0, 8.0)} and not windows(s, TAB) and s.out("crest-plain").count("caller-refused") == 4, "and nothing moved")
    finally:
        keep(s)
        s.close()

    line_pixels(edge, crest, dots)

    # ---- the KWin script says nothing (not loaded): the dots must not vanish ----
    s = Desk(edge)
    try:
        s.gdbus("org.kde.KWin", "/Scripting", "org.kde.kwin.Scripting.unloadScript", "nizho-crest-cover")
        start_dots(s, dots)
        s.plasma("dodgewindows")
        s.until(lambda: prop(s, DOTS, "Bars") == ["Virtual-0"], 8)
        s.window("max")
        s.until(lambda: s.hidden()[0])
        capture(s, "camera")
        check(bool(s.until(lambda: windows(s, PLATE), 5)), "nobody says where the bar is: the dot is at the top middle rather than nowhere")
    finally:
        keep(s)
        s.close()

    # ---- two screens, both with a bar ----
    s = Desk(edge, outputs=2)
    try:
        rest(s, "always")
        start_dots(s, dots)
        s.plasma("dodgewindows", screens=2)
        s.start_crest(crest)
        live.player(s, "one", length=200000000, status="Playing")
        s.until(lambda: len(windows(s, LINE)) == 2, 5)
        s.window("max")
        s.until(lambda: any(b[2] for b in s.bars().values()), 6)
        time.sleep(0.8)
        bars = s.bars()
        one = [n for n, b in bars.items() if b[2]]
        check(len(one) == 1 and len(bars) == 2, "a window covers one bar of two (%s)" % bars)
        x0 = 1920 * int(one[0][-1])
        check(bool(s.until(lambda: windows(s, LINE) == {(x0 + 858.0, 0.0, 204.0, 8.0), (1920 - x0 + 858.0, 32.0, 204.0, 8.0)}, 0.5)), "one line at the very top, one on the other bar (%s)" % windows(s, LINE))
        s.push(x0 + 960)
        s.until(lambda: windows(s, TAB), 2)
        check(last(s, "push") and last(s, "push")["output"] == one[0], "the push names the screen it was on")
        capture(s, "camera")
        check(bool(s.until(lambda: prop(s, DOTS, "Middle") == one and len(windows(s, PLATE)) == 1, 4)), "the dot is at the top middle of that screen only")
    finally:
        keep(s)
        s.close()


def popup(s):
    """Is a panel of the bar open, as the pill's is?"""
    return any(f[0].startswith("org.kde.plasmashell") and float(f[5]) > 200 and float(f[4]) < 1000 and f[7] != "0" for f in (x.split("|") for x in s.lines("Windows")))


def on_bar_checks(edge, crest, dots):
    """The line on the edge of a bar that is shown, with the privacy pill above it and a window that ends at the bar."""
    s = Desk(edge)
    try:
        rest(s, "always")
        start_dots(s, dots)
        s.plasma("none")
        s.script("var b=panels()[0];b.widgets().forEach(function(w){w.remove()});"
                 "b.addWidget('org.kde.plasma.panelspacer');b.addWidget('org.nizho.statuspill');b.addWidget('org.kde.plasma.panelspacer')")
        s.start_crest(crest)
        w = s.window("max")
        shut = lambda: s.until(lambda: not s.panel_open() and not windows(s, TAB), 4)
        for scale in (1, 1.25, 1.5):
            subprocess.run(["kscreen-doctor", "output.Virtual-0.scale.%s" % scale], env=s.env, capture_output=True, timeout=15)
            time.sleep(2)
            mid, away = 960 / scale, (150, 500)
            check(prop(s, CREST, "OnBar") == ["Virtual-0"] and {g[1] for g in windows(s, LINE)} == {32.0}, "%s: the line is on the bar's edge (%s)" % (scale, windows(s, LINE)))
            # every device pixel of the bar's height: who gets the click?
            pill, line = [], []
            for n in range(int(24 * scale), int(36 * scale)):
                y = (n + 0.5) / scale
                before = s.count("lineClick")
                s.click(mid, y)
                time.sleep(0.45)
                if s.count("lineClick") > before:
                    line.append(n)
                if popup(s):
                    pill.append(n)
                    check(not s.panel_open(), "   row %d: the pill's panel is open, Crest is not" % n) if s.panel_open() else None
                if s.panel_open() or popup(s):
                    s.hand("Keys", 1)
                    s.hand("Move", *away)
                    s.until(lambda: not s.panel_open() and not popup(s), 3)
                    time.sleep(0.2)
            top = int(36 * scale) - len(line)
            check(line and line == list(range(top, int(36 * scale))) and pill == list(range(int(24 * scale), top)),
                  "%s: the pill takes the click down to device row %s, the line rows %s, none is lost and none taken twice" % (scale, pill[-1:], line))
            # the window under the bar keeps everything
            s.hand("Move", *away)
            shut()
            clicks, wheels, n = s.out("w-max").count("CLICK"), s.out("w-max").count("WHEEL"), s.count("begin", label="open")
            for i in range(12):
                s.click(mid, 36 + (i + 0.5) / scale)
                s.hand("Wheel")
            time.sleep(0.8)
            check((s.out("w-max").count("CLICK") - clicks, s.out("w-max").count("WHEEL") - wheels) == (12, 12) and s.count("begin", label="open") == n,
                  "%s: the window's first twelve rows keep every click and turn of the wheel (%d, %d), and Crest stays shut" % (scale, s.out("w-max").count("CLICK") - clicks, s.out("w-max").count("WHEEL") - wheels))
            # a rest, on the line and on the lowest of the eight rows
            for y in (34.5, 28.5):
                s.hand("Move", *away)
                shut()
                t = time.monotonic()
                s.hand("Move", mid + 20, y)
                opened = s.until(s.panel_open, 2)
                took = (time.monotonic() - t) * 1000
                check(bool(opened) and 290 <= took <= 700, "%s: resting at %s opens Crest after %.0f ms" % (scale, y, took))
            s.hand("Move", mid, 80)
            time.sleep(1)
            check(s.panel_open(), "%s: down into the panel: it stays open" % scale)
            s.hand("Move", *away)
            check(bool(shut()), "%s: the pointer leaves: it closes" % scale)
            s.click(mid, 35)
            check(bool(s.until(s.panel_open, 1)), "%s: a click on the line opens Crest" % scale)
            s.hand("Move", *away)
            time.sleep(1)
            check(s.panel_open(), "   it stays when the pointer goes")
            s.hand("Keys", 1)
            check(bool(shut()), "   Escape closes it")
            s.click(mid, 35)
            s.until(s.panel_open, 1)
            time.sleep(0.6)
            s.click(*away)
            check(bool(shut()), "   a click outside closes it")
        subprocess.run(["kscreen-doctor", "output.Virtual-0.scale.1"], env=s.env, capture_output=True, timeout=15)
        time.sleep(2)

        # ---- what is no rest ----
        n = s.count("begin", label="open")
        same = lambda: time.sleep(0.6) or s.count("begin", label="open") == n
        for ms in (0, 60, 250):
            for a, b in ((300, 18), (18, 60)):   # up to the pill, down to a tab
                s.hand("Move", 960, a)
                s.hand("Move", 960, 32)
                time.sleep(ms / 1000)
                s.hand("Move", 960, b)
                check(same(), "over the line in %d ms on the way %s: Crest stays shut" % (ms, "to the pill" if b < 32 else "to a tab"))
        for x in range(900, 1020, 4):   # slowly along the edge
            s.hand("Move", x, 33)
            time.sleep(0.08)
        s.hand("Move", 960, 300)
        check(same(), "along the edge at 50 px a second: Crest stays shut")
        s.hand("Button", "true")
        s.hand("Move", 960, 200)
        s.hand("Move", 960, 34)
        time.sleep(0.6)
        s.hand("Button", "false")
        check(same(), "something dragged from the window and let go on the line: Crest stays shut")
        s.hand("Move", 960, 300)
        s.hand("Move", 960, 30)
        s.hand("Wheel")
        check(same(), "the wheel there: Crest stays shut")
        s.hand("Move", 960, 300)
        s.hand("Move", 960, 30)
        s.hand("RightButton", "true")
        s.hand("RightButton", "false")
        check(same(), "the bar's menu there: Crest stays shut")
        s.hand("Keys", 1)
        s.hand("Move", 960, 300)
        time.sleep(0.5)

        # ---- the pill's own panel, and Crest open while the pill is clicked ----
        s.hand("Move", 960, 30)
        s.until(s.panel_open, 1)
        time.sleep(0.5)
        s.hand("Button", "true")
        s.hand("Button", "false")
        check(bool(s.until(lambda: popup(s) and not s.panel_open(), 3)), "Crest came by a rest over the pill's foot, then a click: the pill opens and Crest goes")
        s.hand("Move", 960, 34)
        n = s.count("begin", label="open")
        check(same(), "a rest on the line while the pill's panel is open: Crest stays shut")
        s.hand("Keys", 1)
        s.hand("Move", 200, 800)
        s.until(lambda: not popup(s), 2)

        # ---- the push with the pill there ----
        n = s.count("push")
        s.push()
        check(s.count("push") == n + 1 and bool(s.until(lambda: {g[1] for g in windows(s, TAB)} == {36.0}, 2)), "a push against the top edge over the pill comes to Crest, and the tab comes below the bar")
        s.hand("Move", 200, 800)
        s.until(lambda: not live.tab_shown(s) and windows(s, LINE), 7)

        # ---- when there is no line there is no place for it ----
        f = s.window("full")
        s.until(lambda: not windows(s, LINE), 3)
        clicks, n = s.out("w-full").count("CLICK"), s.count("begin", label="open")
        s.click(960, 34)
        check(same() and s.out("w-full").count("CLICK") == clicks + 1 and prop(s, CREST, "OnBar") == [], "a window fills the screen: it has the click, and a rest does nothing")
        s.stop(f)
        s.hand("Move", 200, 800)
        s.until(lambda: windows(s, LINE), 4)
        p = live.player(s, "one", length=200000000, status="Playing")
        check(bool(s.until(lambda: prop(s, CREST, "LineWidth") == 200, 3)), "music: the line is longer, and so is its place")
        s.hand("Move", 960 + 95, 34)
        check(bool(s.until(s.panel_open, 1)), "a rest at its end opens Crest")
        s.hand("Move", 200, 800)
        shut()
        live.send(p, own="org.nizho.Meeting1")
        s.until(lambda: not windows(s, LINE), 3)
        n = s.count("begin", label="open")
        s.click(960, 34)
        check(same() and prop(s, CREST, "OnBar") == [], "meeting mode: neither click nor rest")
        s.hand("Keys", 1)
        s.hand("Move", 200, 800)
        live.send(p, release="org.nizho.Meeting1")
        s.until(lambda: windows(s, LINE), 3)
        p.kill()
        rest(s, None)
        s.until(lambda: not windows(s, LINE, shown=False), 3)
        time.sleep(1)
        n = s.count("begin", label="open")
        s.hand("Move", 960, 34)
        check(same() and prop(s, CREST, "OnBar") == [] and prop(s, CREST, "LineWidth") == 0, "not chosen: there is no line, and a rest does nothing")
        # "device pixel ratio": Qt's own word for a scale that changes while a window is there
        warn = [e for e in s.events() if e["ev"] in ("qt-error", "qml-error") or (e["ev"] == "qt-warning" and not any(x in e["msg"] for x in live.NOT_HERE + ("device pixel ratio",)))]
        check(not warn, "no Qt or QML warnings (%s)" % (warn[0] if warn else "none"))
    finally:
        keep(s)
        s.close()

    # ---- without the plugin (a new KWin) ----
    s = Desk(edge, plugin=False)
    try:
        rest(s, "always")
        start_dots(s, dots)
        s.plasma("none")
        s.start_crest(crest)
        s.until(lambda: prop(s, CREST, "OnBar") == ["Virtual-0"], 5)
        time.sleep(1)
        s.click(960, 35)
        check(bool(s.until(s.panel_open, 1)), "no plugin: a click on the line still opens Crest")
    finally:
        keep(s)
        s.close()


OLD_KEYS = "[nizho-crest]\n_k_friendly_name=nizho-crest\nshow-crest=%s,Show or hide Crest\n"
TAKEN = "[test-app]\n_k_friendly_name=test-app\ngo=Meta+C,Meta+C,Go\n"


def key_checks(edge, crest):
    """Meta+C: new accounts have it, an account from before gets it once, and what the person chose stays."""
    def saved(s):
        # KDE's own word for it; the file is written some seconds later
        text = s.gdbus("org.kde.kglobalaccel", "/kglobalaccel", "org.kde.KGlobalAccel.shortcutKeys", "['nizho-crest','show-crest','nizho-crest','Show or hide Crest']")
        return [int(k) for k in re.findall(r"\d{5,}|\b[1-9]\d*\b", text.replace("int32", ""))]

    def choose(s, *keys):
        """What System Settings does when the person changes the key."""
        s.gdbus("org.kde.kglobalaccel", "/kglobalaccel", "org.kde.KGlobalAccel.setForeignShortcutKeys",
                "['nizho-crest','show-crest','nizho-crest','Show or hide Crest']", "[%s]" % ",".join("([%d,0,0,0],)" % k for k in keys) if keys else "@a(ai) []")
        time.sleep(0.3)

    def works(s, codes="125+46"):
        """One press opens, the next closes."""
        n = s.count("shortcut")
        s.hand("Keys", codes)
        opened = bool(s.until(s.panel_open, 1.5))
        time.sleep(0.6)
        s.hand("Keys", codes)
        closed = bool(s.until(lambda: not s.panel_open(), 1.5))
        time.sleep(0.6)
        return opened and closed and s.count("shortcut") == n + 2
    c, k = 0x10000000 + 0x43, 0x10000000 + 0x4b

    s = Desk(edge)
    try:
        s.start_crest(crest)
        check(saved(s) == [c] and works(s), "a new account: Meta+C opens Crest and closes it, and nothing plays (%s)" % saved(s))
        s.hand("Keys", "125+46")
        s.until(s.panel_open, 1)
        time.sleep(0.6)
        s.hand("Keys", 1)
        check(bool(s.until(lambda: not s.panel_open(), 1.5)), "Escape closes it too")
        s.plasma("dodgewindows")
        time.sleep(1)
        check(not s.hidden()[0] and works(s), "with the top bar shown")
        s.window("max")
        s.until(lambda: s.hidden()[0], 6)
        check(s.hidden()[0] and works(s), "and hidden")
        choose(s)
        s.start_crest(crest)
        check(saved(s) == [] and not works(s), "the person takes the key away: the next start leaves it so")
        choose(s, k)
        s.start_crest(crest)
        check(saved(s) == [k] and works(s, "125+37"), "the person's own key stays, and works")
    finally:
        keep(s)
        s.close()

    s = Desk(edge, shortcuts=OLD_KEYS % "none,none")
    try:
        s.start_crest(crest)
        check(saved(s) == [c] and works(s), "an account that ran Crest without a key: it gets Meta+C")
        choose(s)
        s.start_crest(crest)
        s.start_crest(crest)
        check(saved(s) == [], "and only once: taken away, it stays away")
    finally:
        keep(s)
        s.close()

    for before, keys, says in ((OLD_KEYS % "Meta+K,none", [k], "a key that the person had set is kept"),
                               (TAKEN + OLD_KEYS % "none,none", [], "Meta+C is another program's: it keeps it"),
                               (TAKEN, [], "a new account where Meta+C is another program's: it keeps it")):
        s = Desk(edge, shortcuts=before)
        try:
            s.start_crest(crest)
            first = saved(s)
            s.start_crest(crest)
            other = s.gdbus("org.kde.kglobalaccel", "/kglobalaccel", "org.kde.KGlobalAccel.shortcutKeys", "['test-app','go','','']")
            check(first == saved(s) == keys and (before.startswith(TAKEN)) == (str(c) in other), "%s (%s, %s)" % (says, saved(s), other))
        finally:
            keep(s)
            s.close()


def line_pixels(edge, crest, dots):
    """The line over a window at every scale, read back from the screen: 3 px of line, then the rim."""
    try:
        from PIL import Image
    except ImportError:
        print("SKIP: the line's pixels (needs Pillow)")
        return
    s = Desk(edge)
    try:
        rest(s, "always")
        start_dots(s, dots)
        s.plasma("dodgewindows")
        s.start_crest(crest)
        s.window("max")
        s.until(lambda: s.hidden() == (True, True) and windows(s, LINE), 8)
        for scale in (1, 1.25, 1.5, 1.75, 2):
            subprocess.run(["kscreen-doctor", "output.Virtual-0.scale.%s" % scale], env=s.env, capture_output=True, timeout=15)
            time.sleep(2)
            path = os.path.join(s.home, "line.png")
            shot(s, path)
            im = Image.open(path).convert("RGB")
            mid = im.width // 2
            rows = [im.getpixel((mid, y)) for y in range(round(4 * scale) + 1)]
            h = int(3 * scale + 0.5)
            check(len(set(rows[:h])) == 1 and rows[h] != rows[0] and len(set(rows[h:-1])) == 1 and rows[-1] == (0xe4, 0xe6, 0xea),
                  "%s: %d rows of line, %d of rim, then the window (%s)" % (scale, h, round(4 * scale) - h, " ".join("%02x%02x%02x" % r for r in rows)))

        # ---- a low battery (at 200 %: the line is 192 or 400 pixels wide around the middle, 960) ----
        def ends(colour):
            """How wide the line of this colour is in its second row, 0 for none."""
            path = os.path.join(s.home, "low.png")
            shot(s, path)
            im = Image.open(path).convert("RGB")
            return sum(im.getpixel((x, 1)) == colour for x in range(im.width))
        warn, ink = (0xb4, 0x53, 0x09), rows[0]
        power = s.spawn("upower", sys.executable, os.path.abspath(__file__), "--upower", stdin=subprocess.PIPE)
        say = lambda **k: (power.stdin.write((json.dumps(k) + "\n").encode()), power.stdin.flush(), time.sleep(0.6))
        s.until(lambda: "ready" in s.out("upower"))
        time.sleep(0.5)
        check(ends(ink) == 192 and ends(warn) == 0, "the battery is at 80 %: the line as ever")
        say(Percentage=20.0)
        check(ends(warn) == 192 and ends(ink) == 0, "20 %, on battery: the line takes the warning colour")
        n = len([e for e in s.events() if e["ev"] == "lineFrame"])
        say(Percentage=19.0)
        time.sleep(5)
        check(len([e for e in s.events() if e["ev"] == "lineFrame"]) == n, "and stands still: nothing is drawn in 5 s, nor for the next percent")
        p = live.player(s, "one", length=200000000, status="Playing")
        time.sleep(1.5)
        check(ends(warn) == 400, "music: longer, all of it in the warning colour (%d)" % ends(warn))
        p.kill()
        time.sleep(1.5)
        say(OnBattery=False)
        check(ends(ink) == 192 and ends(warn) == 0, "the charger is in: as before")
        say(OnBattery=True)
        power.kill()
        time.sleep(1)
        check(ends(warn) == 0, "nobody tells about the battery: no warning")
    finally:
        keep(s)
        s.close()


def pictures(edge, crest, dots, to):
    """The line, the plate and the tab under the dots, for the eye: whole screens in the colours of Nizho, light and dark."""
    os.makedirs(to, exist_ok=True)
    for look in ("light", "dark"):
        s = Desk(edge)
        try:
            shutil.copy(ROOT / "desktop" / {"light": "NizhoLight.colors", "dark": "Nizho.colors"}[look], s.env["XDG_CONFIG_HOME"] + "/kdeglobals")
            s.env["XDG_CURRENT_DESKTOP"] = "KDE"   # programs take their colours from kdeglobals
            rest(s, "always")
            start_dots(s, dots)
            s.plasma("dodgewindows")
            s.start_crest(crest)
            p = live.player(s, "one", title="A title long enough to meet the dots", length=200000000, status="Playing")
            for scale in ("1", "1.25", "1.5", "2"):
                subprocess.run(["kscreen-doctor", "output.Virtual-0.scale." + scale], env=s.env, capture_output=True, timeout=15)
                time.sleep(1.5)
                name = lambda what: os.path.join(to, "%s-%s-%s.png" % (what, look, scale))
                shot(s, name("bar-music"))
                w = s.window("max")
                s.until(lambda: s.hidden()[0], 6)
                time.sleep(0.8)
                shot(s, name("line-music"))
                capture(s, "camera", "microphone", "screen")
                s.until(lambda: windows(s, PLATE), 5)
                time.sleep(0.5)
                shot(s, name("plate"))
                s.push(int(960 / float(scale)))
                s.hand("Move", int(960 / float(scale)), 12)
                time.sleep(0.8)
                shot(s, name("tab-plate"))
                capture(s, "camera")
                time.sleep(6)   # the titles come back 5 s after the last share
                shot(s, name("tab-camera"))
                s.hand("Move", 200, 400)
                capture(s)
                live.send(p, set={"status": "Stopped"})
                time.sleep(6)
                shot(s, name("line"))
                s.push(int(960 / float(scale)))
                s.hand("Move", int(960 / float(scale)), 12)
                time.sleep(0.8)
                shot(s, name("tab-time"))
                s.hand("Move", 200, 400)
                time.sleep(1)
                s.stop(w)
                time.sleep(1.5)
                shot(s, name("bar"))
                live.send(p, set={"status": "Playing"})
                time.sleep(1)
        finally:
            s.close()


def keep(s):
    """The logs of a failed run stay in $CREST_TEST_KEEP."""
    to = os.environ.get("CREST_TEST_KEEP")
    if to and live.fails:
        try:
            shutil.copytree(s.home, to, dirs_exist_ok=True, ignore=shutil.ignore_patterns(".cache", "plugins", ".local", ".config", "qml"), symlinks=True)
        except (OSError, shutil.Error) as e:   # the session must still be closed
            print("      logs not kept: %s" % str(e)[:200])


def main():
    if len(sys.argv) > 1 and sys.argv[1] == "--stand-in":
        stand_in(sys.argv[2], sys.argv[3], json.loads(sys.argv[4]))
        return 0
    if len(sys.argv) > 1 and sys.argv[1] == "--upower":
        upower()
        return 0
    args = sys.argv[1:]
    to = args[args.index("--pictures") + 1] if "--pictures" in args else None
    if to:
        i = args.index("--pictures")
        del args[i:i + 2]
    only = args[args.index("--only") + 1] if "--only" in args else None   # keys, bar, edge or crest
    if only:
        i = args.index("--only")
        del args[i:i + 2]
    if not args:
        return live.skip("the plugin of desktop/kwin-crest-edge built with -DNIZHO_TEST_HAND=ON")
    if len(args) not in (1, 3) or not os.path.exists(os.path.join(args[0], "nizho-test-hand.so")):
        print(__doc__)
        return 2
    missing = [t for t in ("kwin_wayland", "dbus-daemon", "gdbus", "plasmashell", "qml6") if not shutil.which(t)]
    if missing:
        return live.skip(", ".join(missing))
    real_bus = "/run/user/%d/bus" % os.getuid()
    had_bus = os.stat(real_bus).st_ino if os.path.exists(real_bus) else None
    programs = [os.path.abspath(a) for a in args]
    if to:
        pictures(*programs, to)
    elif only:
        {"keys": lambda: key_checks(*programs[:2]), "bar": lambda: on_bar_checks(*programs), "edge": lambda: edge_checks(programs[0]), "crest": lambda: crest_checks(*programs)}[only]()
    else:
        edge_checks(programs[0])
        if len(programs) == 3:
            key_checks(*programs[:2])
            on_bar_checks(*programs)
            crest_checks(*programs)
    check((os.stat(real_bus).st_ino if os.path.exists(real_bus) else None) == had_bus, "the real session's bus is untouched")
    print("%d failure(s)" % len(live.fails))
    return 1 if live.fails else 0


if __name__ == "__main__":
    sys.exit(main())
