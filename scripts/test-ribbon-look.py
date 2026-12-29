#!/usr/bin/env python3
"""The Ribbon Dock switched between light and dark while it runs: the same pixels as a dock started that way.

Run by hand (needs kwin_wayland, spectacle, Pillow, a dock built with -DRIBBON_TEST_HOOKS=ON and the test
pointer, desktop/kwin-crest-edge built with -DNIZHO_TEST_HAND=ON):

  scripts/test-ribbon-look.py BUILD/nizho-ribbon-dock EDGE-BUILD [--pictures DIR]

Pinned apps with none open; made-up apps (open, in use, asking for attention); more apps than fit. All with
three desktops and the Trash end; the
dock at rest, with a name label and with a menu open. A hidden KWin of its own.
"""
import importlib.util
import json
import os
import shutil
import subprocess
import sys
import time
from pathlib import Path

from PIL import Image, ImageChops

sys.dont_write_bytecode = True
HERE = Path(__file__).resolve().parent
_spec = importlib.util.spec_from_file_location("live", HERE / "test-crest-live.py")
live = importlib.util.module_from_spec(_spec)
_spec.loader.exec_module(live)
check = live.check
ICON = '<svg xmlns="http://www.w3.org/2000/svg" width="64" height="64"><rect x="8" y="8" width="48" height="48" rx="10" fill="#4a7fd0"/></svg>'
ICONS = ("system-file-manager", "utilities-terminal", "firefox", "nizho-settings", "gwenview")


def main():
    dock, edge = os.path.abspath(sys.argv[1]), os.path.abspath(sys.argv[2])
    keep = sys.argv[sys.argv.index("--pictures") + 1] if "--pictures" in sys.argv else None

    def prepare(s):
        plugins = os.path.join(s.home, "plugins/kwin/plugins")
        os.makedirs(plugins)
        shutil.copy(os.path.join(edge, "nizho-test-hand.so"), plugins)
        s.env["QT_PLUGIN_PATH"] = os.path.join(s.home, "plugins")

    s = live.Session(1, prepare)
    try:
        def hand(method, *args):
            s.gdbus("org.nizho.TestHand", "/Hand", "org.nizho.TestHand." + method, "--", *[str(a) for a in args])

        def click(button, x, y):
            hand("Move", x, y)
            time.sleep(0.3)
            hand(button, "true")
            hand(button, "false")

        for n in (1, 2):
            s.gdbus("org.kde.KWin", "/VirtualDesktopManager", "org.kde.KWin.VirtualDesktopManager.createDesktop", str(n), "Desktop %d" % (n + 1))
        icons = os.path.join(s.home, "icons")
        os.makedirs(icons)
        for name in ICONS:
            Path(icons, name + ".svg").write_text(ICON)
        rc = os.path.join(s.env["XDG_CONFIG_HOME"], "nizho-ribbon-dockrc")

        def look(theme):
            subprocess.run(["kwriteconfig6", "--file", rc, "--group", "General", "--key", "Theme", theme], env=s.env, check=True)
            time.sleep(2)

        probes = os.path.join(s.home, "probes.json")

        apps = os.path.join(s.env["XDG_DATA_HOME"], "applications")
        os.makedirs(apps, exist_ok=True)
        pins = ["made.up.%d" % n for n in range(5)]
        for name in pins:
            Path(apps, name + ".desktop").write_text("[Desktop Entry]\nType=Application\nName=%s\nExec=true\nIcon=%s\n" % (name, os.path.join(icons, ICONS[0] + ".svg")))

        def start(count):
            log = open(os.path.join(s.home, "dock.log"), "w")
            # no count: the desktop's own task list with pinned apps only, none of them open, as just after signing in
            what = ["--fake-tasks", "state4", "--fake-count", str(count), "--icons-dir", icons] if count else ["--pins", ";".join(pins)]
            p = subprocess.Popen([dock, "--trace", *what, "--trash",
                                  "--probe-file", probes, "--idle-check", "600"],   # without it a test build ends after its self-check
                                 env=s.env, stdout=log, stderr=log)
            s.procs.append(p)
            time.sleep(3)
            check(p.poll() is None, "the dock is up")
            return p

        def stop(p):
            p.terminate()
            p.wait(10)

        def shot(name):
            to = os.path.join(s.home, name + ".png")
            subprocess.run(["spectacle", "-b", "-n", "-f", "-o", to], env=s.env, capture_output=True, timeout=30, check=True)
            if keep:
                shutil.copy(to, keep)
            return Image.open(to).convert("RGB").crop((0, 560, 1920, 1080))

        def states(tag):
            app = json.loads(Path(probes).read_text())["slots"][1]
            x, y = app["x"], app["y"]
            hand("Move", 960, 200)
            time.sleep(1)
            got = {"rest": shot(tag + "-rest")}
            hand("Move", x, y)
            time.sleep(1.5)
            got["label"] = shot(tag + "-label")
            click("RightButton", x, y)
            time.sleep(1.2)
            got["menu"] = shot(tag + "-menu")
            click("Button", 960, 200)
            time.sleep(1)
            return got

        for count, what in ((0, "no app open"), (5, "apps"), (30, "more apps than fit")):
            look("Dark")
            p = start(count)
            dark = states("dark-%d" % count)
            look("Light")
            turned = states("turned-light-%d" % count)
            stop(p)
            p = start(count)
            light = states("light-%d" % count)
            look("Dark")
            back = states("turned-dark-%d" % count)
            stop(p)
            # a picture of nothing would agree with another of nothing
            for name, got in (("dark", dark), ("light", light)):
                check(got["rest"].getbbox() is not None and got["label"].tobytes() != got["rest"].tobytes()
                      and got["menu"].tobytes() != got["label"].tobytes(), "%s, %s: the dock, a label and a menu are in the pictures" % (what, name))
            for state in ("rest", "label", "menu"):
                for name, a, b in (("to light", turned, light), ("to dark", back, dark)):
                    box = ImageChops.difference(a[state], b[state]).getbbox()
                    check(box is None, "%s, %s, switched %s: as a dock started so%s" % (what, state, name, "" if box is None else " (differs in %s)" % (box,)))
    finally:
        s.close()
    print("%d failed" % len(live.fails))
    return 1 if live.fails else 0


sys.exit(main())
