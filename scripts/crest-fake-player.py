#!/usr/bin/env python3
"""A stand-in MPRIS player for scripts/test-crest-live.py. It plays no sound.

It owns org.mpris.MediaPlayer2.<name> on the bus in DBUS_SESSION_BUS_ADDRESS and refuses any bus
under /run/user, so it can never appear in a real session. It reads one JSON command per line:
{"set": {"title": .., "artist": .., "art": .., "length": microseconds or null, "status": ..}},
{"flood": N} (N changes of the title, sent at once), {"artflood": {"files": [..], "seconds": S,
"per_second": R}} (a new title and the next picture R times a second), {"own": name} or
{"release": name} (a bus name, to stand for the meeting service) or {"quit": true}. It prints one
line for every method called on it.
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
    md = {"mpris:trackid": GLib.Variant("o", "/track/%d" % track), "xesam:title": GLib.Variant("s", state["title"]),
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


def method(_c, _sender, _path, _iface, what, _args, invocation):
    print(what, flush=True)
    invocation.return_value(None)
    if what == "PlayPause":
        set_state({"status": "Paused" if state["status"] == "Playing" else "Playing"})
    else:
        set_state({"title": what + " pressed"})


owned = {}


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
    if "own" in c:
        owned[c["own"]] = Gio.bus_own_name_on_connection(bus, c["own"], Gio.BusNameOwnerFlags.NONE, None, None)
    if "release" in c:
        Gio.bus_unown_name(owned.pop(c["release"]))
    if c.get("quit"):
        loop.quit()
    return True


bus = Gio.DBusConnection.new_for_address_sync(
    ADDRESS, Gio.DBusConnectionFlags.AUTHENTICATION_CLIENT | Gio.DBusConnectionFlags.MESSAGE_BUS_CONNECTION, None, None)
for iface in Gio.DBusNodeInfo.new_for_xml(XML).interfaces:
    # the newer name of this call is not in the PyGObject of every test machine
    with warnings.catch_warnings():
        warnings.simplefilter("ignore")
        bus.register_object(OBJECT, iface, method, lambda _c, _s, _p, _i, key: prop(key), None)
loop = GLib.MainLoop()
Gio.bus_own_name_on_connection(bus, "org.mpris.MediaPlayer2." + name, Gio.BusNameOwnerFlags.NONE,
                               lambda *a: print("ready", flush=True), None)
with warnings.catch_warnings():
    warnings.simplefilter("ignore")
    GLib.unix_fd_add_full(GLib.PRIORITY_DEFAULT, sys.stdin.fileno(), GLib.IOCondition.IN | GLib.IOCondition.HUP, command)
loop.run()
