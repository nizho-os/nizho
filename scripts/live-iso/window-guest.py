#!/usr/bin/env python3
"""The part of the window test that runs inside the live system. window.py sends it there over SSH; it is
not on the ISO and not in the image.

  tree      (as the account that owns the window) for every line on stdin, prints what Nizho Install's
            window shows, from its accessibility tree, which is what a screen reader gets: one JSON list,
            in the window's order, of {"role", "text", "on" (can be used), "set" (pressed or ticked),
            "focus" (has the keyboard), "box": [x, y, width, height] in the window's pixels, "in": [numbers of
            the widgets around it]}
  listen    (as that account) prints "ready", then every sentence the window hands to a screen reader, as JSON
  hold N..  (as root) stops the installer's plan number N of this window as soon as it starts, one after
            the other, and prints "held N PID". `kill -CONT PID` lets it answer, late.
  apply     (as root) prints the command line of every install (the backend's apply) that runs now, as JSON
"""
import json
import os
import re
import signal
import sys
import time

BACKEND = "/usr/libexec/nizho-install"
A = "org.a11y.atspi."
ROLES = {2: "alert", 7: "checkbox", 16: "dialog", 23: "window", 29: "label", 40: "password", 43: "button", 49: "scroll", 62: "toggle"}
CHECKED, FOCUSED, PRESSED, SENSITIVE, SHOWING = 4, 12, 20, 24, 25


def connect():
    from gi.repository import Gio

    session = Gio.bus_get_sync(Gio.BusType.SESSION, None)
    address = session.call_sync("org.a11y.Bus", "/org/a11y/bus", "org.a11y.Bus", "GetAddress", None, None, 0, 10000, None).unpack()[0]
    flags = Gio.DBusConnectionFlags.AUTHENTICATION_CLIENT | Gio.DBusConnectionFlags.MESSAGE_BUS_CONNECTION
    return Gio.DBusConnection.new_for_address_sync(address, flags, None, None)


def listen():
    from gi.repository import Gio, GLib

    bus = connect()
    # The window sends events only when somebody has asked for them.
    bus.call_sync("org.a11y.atspi.Registry", "/org/a11y/atspi/registry", A + "Registry", "RegisterEvent", GLib.Variant("(sass)", ("object:announcement", [], "")), None, 0, 10000, None)
    said = lambda _bus, _from, _path, _iface, _name, args: print(json.dumps(args.unpack()[3]), flush=True)
    bus.signal_subscribe(None, A + "Event.Object", "Announcement", None, None, Gio.DBusSignalFlags.NONE, said)
    signal.signal(signal.SIGPIPE, signal.SIG_DFL)  # ends without a word when window.py has heard enough
    print("ready", flush=True)
    GLib.MainLoop().run()


def tree():
    from gi.repository import GLib

    bus = connect()

    def ask(ref, iface, method, args=None, none=((),)):
        # A widget can go away between two questions, and not every widget has a place.
        try:
            return bus.call_sync(ref[0], ref[1], iface, method, args, None, 0, 5000, None).unpack()
        except GLib.Error:
            return none

    def walk(ref, around, out):
        low, high = (ask(ref, A + "Accessible", "GetState")[0] or (0, 0))
        state = low | high << 32
        if not state >> SHOWING & 1 and around:
            return
        role = ask(ref, A + "Accessible", "GetRole", none=(0,))[0]
        name = ask(ref, "org.freedesktop.DBus.Properties", "Get", GLib.Variant("(ss)", (A + "Accessible", "Name")), ("",))[0]
        box = ask(ref, A + "Component", "GetExtents", GLib.Variant("(u)", (1,)))[0]
        n = len(out)
        out.append({"role": ROLES.get(role, role), "text": name, "on": bool(state >> SENSITIVE & 1),
                    "set": bool(state >> PRESSED & 1 or state >> CHECKED & 1), "focus": bool(state >> FOCUSED & 1), "box": list(box), "in": around})
        for child in ask(ref, A + "Accessible", "GetChildren")[0]:
            walk(child, around + [n], out)

    root = ("org.a11y.atspi.Registry", "/org/a11y/atspi/accessible/root")
    for _ in sys.stdin:
        out = []
        for app in ask(root, A + "Accessible", "GetChildren")[0]:
            for window in ask(app, A + "Accessible", "GetChildren")[0]:
                walk(window, [], out)
        print(json.dumps(out), flush=True)


def parent(pid):
    """What the parent of this process runs."""
    try:
        with open(f"/proc/{pid}/stat") as f:
            above = f.read().rsplit(")", 1)[1].split()[1]
        with open(f"/proc/{above}/cmdline") as f:
            return f.read().split("\0")[0]
    except OSError:
        return ""


def running(command):
    """(pid, words) of every installer that runs `command` now; not the pkexec that started it."""
    for pid in filter(str.isdigit, os.listdir("/proc")):
        try:
            with open(f"/proc/{pid}/cmdline", "rb") as f:
                words = f.read().decode(errors="replace").split("\0")[:-1]
        except OSError:
            continue
        # A program that it starts is a copy of it for a moment, with the same command line.
        if words[:2] == [BACKEND, command] and parent(pid) != BACKEND:
            yield int(pid), words


def hold(numbers):
    for n in numbers:
        found = None
        while not found:
            time.sleep(0.003)
            for pid, words in running("plan"):
                if re.search(rf"/plan-[0-9a-f-]+-{n}\.json$", words[words.index("--out") + 1] if "--out" in words[:-1] else ""):
                    os.kill(pid, signal.SIGSTOP)
                    found = pid
                    break
        print("held", n, found, flush=True)


if sys.argv[1] == "tree":
    tree()
elif sys.argv[1] == "listen":
    listen()
elif sys.argv[1] == "hold":
    hold(sys.argv[2:])
elif sys.argv[1] == "apply":
    print(json.dumps([words for _, words in running("apply")]))
