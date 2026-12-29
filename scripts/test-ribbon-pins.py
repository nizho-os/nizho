#!/usr/bin/env python3
"""The Ribbon Dock's pins when an app is uninstalled while the dock runs, in a hidden KWin of its own.

Run by hand (needs kwin_wayland, dbus-daemon, the desktop's task manager modules and a built dock):

  cmake -S desktop/nizho-ribbon-dock -B /tmp/ribbon && cmake --build /tmp/ribbon
  scripts/test-ribbon-pins.py /tmp/ribbon/nizho-ribbon-dock

The two apps are made up; "uninstalled" is their .desktop file moved out of the folder.
"""
import importlib.util
import json
import os
import subprocess
import sys
import time

sys.dont_write_bytecode = True
HERE = os.path.dirname(os.path.abspath(__file__))
spec = importlib.util.spec_from_file_location("live", os.path.join(HERE, "test-crest-live.py"))
live = importlib.util.module_from_spec(spec)
spec.loader.exec_module(live)


def main():
    binary = os.path.abspath(sys.argv[1])
    s = live.Session(1)
    try:
        apps = os.path.join(s.env["XDG_DATA_HOME"], "applications")
        os.makedirs(apps, exist_ok=True)
        for name in ("made.up.one", "made.up.two"):
            with open(os.path.join(apps, name + ".desktop"), "w") as f:
                f.write("[Desktop Entry]\nType=Application\nName=%s\nExec=true\nIcon=utilities-terminal\n" % name)
        with open(os.path.join(s.env["XDG_CONFIG_HOME"], "nizho-ribbon-dockrc"), "w") as f:
            f.write("[General]\nPins=made.up.one;made.up.two\n")
        log = os.path.join(s.home, "dock.log")
        with open(log, "w") as out:
            dock = subprocess.Popen([binary, "--trace"], env=s.env, stdout=out, stderr=out)
            s.procs.append(dock)

        def pins():
            found = None
            with open(log) as f:
                for line in f:
                    try:
                        event = json.loads(line.removeprefix("J "))
                    except ValueError:
                        continue
                    if event.get("ev") in ("start", "pins"):
                        found = event.get("pins", "").split()
            return found

        def becomes(want, seconds=6):
            end = time.monotonic() + seconds
            while time.monotonic() < end and pins() != want:
                time.sleep(0.2)
            return pins() == want

        one, two = "applications:made.up.one.desktop", "applications:made.up.two.desktop"
        live.check(becomes([one, two], 15), "both pins at the start: %s" % pins())
        time.sleep(1)
        live.check(dock.poll() is None, "the dock is up")
        kept = os.path.join(s.home, "kept.desktop")
        os.rename(os.path.join(apps, "made.up.two.desktop"), kept)
        live.check(becomes([one]), "an app uninstalled while the dock runs leaves no slot: %s" % pins())
        os.rename(kept, os.path.join(apps, "made.up.two.desktop"))
        live.check(becomes([one, two]), "installed again, its pin is back in its place: %s" % pins())
        with open(os.path.join(s.env["XDG_CONFIG_HOME"], "nizho-ribbon-dockrc")) as f:
            live.check("made.up.one;made.up.two" in f.read(), "the kept list is not rewritten")
    finally:
        s.close()
    print("%d failed" % len(live.fails))
    return 1 if live.fails else 0


sys.exit(main())
