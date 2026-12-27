#!/usr/bin/env python3
"""A stand-in MPRIS player for scripts/test-crest-live.py. It plays no sound.

It owns org.mpris.MediaPlayer2.<name> on the bus in DBUS_SESSION_BUS_ADDRESS and refuses any bus
under /run/user, so it can never appear in a real session. It reads one JSON command per line:
{"set": {"title": .., "artist": .., "art": .., "length": microseconds or null, "status": ..}},
{"flood": N} (N changes of the title, sent at once), {"artflood": {"files": [..], "seconds": S,
"per_second": R}} (a new title and the next picture R times a second), {"own": name} or
{"release": name} (a bus name, to stand for the meeting service), {"captures": text} (it becomes the
privacy dots of the brand in "brand", default nizho, and publishes that `Captures` text with the
`State` in "state", default "ok"; "gap" waits that many seconds between the two change messages,
"own_only" takes the name without an object behind it, "announce": false sends no change message) or
{"quit": true}. It prints one line for every method called on it, with its
arguments; "oddtrack" in its first state gives the song an id that is no object path, as some players do. With "late": seconds in its first
state it answers nothing for that long after it took its name, as a player that is still starting.
"""
import json
import os
import sys
import time
import warnings

from gi.repository import Gio, GLib

ADDRESS = os.environ.get("DBUS_SESSION_BUS_ADDRESS", "")
if "/run/user/" in ADDRESS or "/tmp/" not in ADDRESS:
    sys.exit("refusing: not a test bus")

XML = """<node>
<interface name="org.mpris.MediaPlayer2">
  <property name="Identity" type="s" access="read"/>
  <property name="DesktopEntry" type="s" access="read"/>
</interface>
<interface name="org.mpris.MediaPlayer2.Player">
  <method name="PlayPause"/><method name="Next"/><method name="Previous"/>
  <method name="SetPosition"><arg type="o" direction="in"/><arg type="x" direction="in"/></method>
  <method name="Seek"><arg type="x" direction="in"/></method>
  <signal name="Seeked"><arg type="x"/></signal>
  <property name="PlaybackStatus" type="s" access="read"/>
  <property name="Metadata" type="a{sv}" access="read"/>
  <property name="Position" type="x" access="read"/>
  <property name="Rate" type="d" access="read"/>
  <property name="CanControl" type="b" access="read"/>
  <property name="CanPlay" type="b" access="read"/>
  <property name="CanPause" type="b" access="read"/>
  <property name="CanGoNext" type="b" access="read"/>
  <property name="CanGoPrevious" type="b" access="read"/>
  <property name="CanSeek" type="b" access="read"/>
</interface>
</node>"""
PLAYER = "org.mpris.MediaPlayer2.Player"
OBJECT = "/org/mpris/MediaPlayer2"

name = sys.argv[1]
state = {"identity": name.title(), "title": "La mer", "artist": "Claude Debussy", "art": "",
         "length": 538000000, "status": "Playing"}
if len(sys.argv) > 2:
    state.update(json.loads(sys.argv[2]))
base, since, track = 106000000, time.monotonic(), 1


def position():
    return base + (int((time.monotonic() - since) * 1000000) if state["status"] == "Playing" else 0)


def metadata():
    md = {"mpris:trackid": GLib.Variant("s", "track:%d" % track) if state.get("oddtrack") else GLib.Variant("o", "/track/%d" % track), "xesam:title": GLib.Variant("s", state["title"]),
          "xesam:artist": GLib.Variant("as", [state["artist"]])}
    if state["art"]:
        md["mpris:artUrl"] = GLib.Variant("s", state["art"])
    if state["length"] is not None:
        md["mpris:length"] = GLib.Variant("x", state["length"])
    return md


def prop(key):
    if key == "DesktopEntry":
        return GLib.Variant("s", state.get("entry", ""))
    if key == "Identity":
        return GLib.Variant("s", state["identity"])
    if key == "PlaybackStatus":
        return GLib.Variant("s", state["status"])
    if key == "Metadata":
        return GLib.Variant("a{sv}", metadata())
    if key == "Position":
        return GLib.Variant("x", position())
    if key == "Rate":
        return GLib.Variant("d", 1.0)
    return GLib.Variant("b", True)


def changed(*keys):
    bus.emit_signal(None, OBJECT, "org.freedesktop.DBus.Properties", "PropertiesChanged",
                    GLib.Variant("(sa{sv}as)", (PLAYER, {k: prop(k) for k in keys}, [])))


def set_state(new):
    global base, since, track
    base, since = position(), time.monotonic()
    keys = []
    if "status" in new:
        keys.append("PlaybackStatus")
    if set(new) & {"title", "artist", "art", "length"}:
        keys.append("Metadata")
        if "title" in new:
            track, base = track + 1, 0
    state.update(new)
    changed(*keys)


def method(_c, _sender, _path, _iface, what, args, invocation):
    global base, since
    print(" ".join([what] + [str(a) for a in args.unpack()]), flush=True)
    invocation.return_value(None)
    if what in ("SetPosition", "Seek"):
        to = args.unpack()[-1] + (position() if what == "Seek" else 0)
        if what == "Seek" or args.unpack()[0] == "/track/%d" % track and 0 <= to <= state["length"]:
            base, since = to, time.monotonic()
            bus.emit_signal(None, OBJECT, PLAYER, "Seeked", GLib.Variant("(x)", (to,)))
        return
    if what == "PlayPause":
        set_state({"status": "Paused" if state["status"] == "Playing" else "Playing"})
    else:
        set_state({"title": what + " pressed"})


owned = {}
dots = {"Captures": "[]", "State": "ok", "name": None}


def captures(text, state, brand, gap=0, own_only=False, announce=True):
    """Stand for the privacy dots: own their name, serve `State` and `Captures`, tell when they change."""
    name, path = "org.%s.PrivacyIndicator" % brand, "/org/%s/PrivacyIndicator" % brand
    dots["Captures"], dots["State"] = text, state
    if dots["name"] is None:
        dots["name"] = name
        Gio.bus_own_name_on_connection(bus, name, Gio.BusNameOwnerFlags.NONE, None, None)
    if own_only:
        return
    if not dots.get("object"):
        dots["object"] = True
        xml = ('<node><interface name="%s"><property name="Captures" type="s" access="read"/>'
               '<property name="State" type="s" access="read"/></interface></node>' % name)
        with warnings.catch_warnings():
            warnings.simplefilter("ignore")
            bus.register_object(path, Gio.DBusNodeInfo.new_for_xml(xml).interfaces[0], None,
                                lambda _c, _s, _p, _i, key: GLib.Variant("s", dots[key]), None)
    if not announce:
        return
    # State first, then the list, as the real dots do: two messages. Like them, a question asked in
    # between is answered with both new values.
    for key in ("State", "Captures"):
        bus.emit_signal(None, path, "org.freedesktop.DBus.Properties", "PropertiesChanged",
                        GLib.Variant("(sa{sv}as)", (name, {key: GLib.Variant("s", dots[key])}, [])))
        bus.flush_sync(None)
        if key == "State" and gap:
            end = time.monotonic() + gap
            while time.monotonic() < end:
                GLib.MainContext.default().iteration(False)
                time.sleep(0.005)


def art_flood(files, seconds, per_second):
    end, n = time.monotonic() + seconds, [0]

    def step():
        global track
        n[0] += 1
        track += 1
        state["title"], state["art"] = "Cover %d" % n[0], "file://" + files[n[0] % len(files)]
        changed("Metadata")
        if time.monotonic() < end:
            return True
        bus.flush_sync(None)
        print("artflooded %d" % n[0], flush=True)
        return False
    GLib.timeout_add(int(1000 / per_second), step)


def command(_fd, condition):
    line = sys.stdin.readline()
    if not line:
        loop.quit()
        return False
    c = json.loads(line)
    if "set" in c:
        set_state(c["set"])
    if "flood" in c:
        for i in range(c["flood"]):
            state["title"] = "Change %d" % (i + 1)
            changed("Metadata")
        bus.flush_sync(None)
        print("flooded", flush=True)
    if "artflood" in c:
        art_flood(c["artflood"]["files"], c["artflood"]["seconds"], c["artflood"]["per_second"])
    if "captures" in c:
        captures(c["captures"], c.get("state", "ok"), c.get("brand", "nizho"), c.get("gap", 0), c.get("own_only", False), c.get("announce", True))
    if "own" in c:
        owned[c["own"]] = Gio.bus_own_name_on_connection(bus, c["own"], Gio.BusNameOwnerFlags.NONE, None, None)
    if "release" in c:
        Gio.bus_unown_name(owned.pop(c["release"]))
    if c.get("quit"):
        loop.quit()
    return True


bus = Gio.DBusConnection.new_for_address_sync(
    ADDRESS, Gio.DBusConnectionFlags.AUTHENTICATION_CLIENT | Gio.DBusConnectionFlags.MESSAGE_BUS_CONNECTION, None, None)


def serve():
    for iface in Gio.DBusNodeInfo.new_for_xml(XML).interfaces:
        # the newer name of this call is not in the PyGObject of every test machine
        with warnings.catch_warnings():
            warnings.simplefilter("ignore")
            bus.register_object(OBJECT, iface, method, lambda _c, _s, _p, _i, key: prop(key), None)
    return False


if state.get("late"):
    GLib.timeout_add(int(1000 * state["late"]), serve)
else:
    serve()
loop = GLib.MainLoop()
Gio.bus_own_name_on_connection(bus, "org.mpris.MediaPlayer2." + name, Gio.BusNameOwnerFlags.NONE,
                               lambda *a: print("ready", flush=True), None)
with warnings.catch_warnings():
    warnings.simplefilter("ignore")
    GLib.unix_fd_add_full(GLib.PRIORITY_DEFAULT, sys.stdin.fileno(), GLib.IOCondition.IN | GLib.IOCondition.HUP, command)
loop.run()
