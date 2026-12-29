#!/usr/bin/env python3
"""A second screen with a real plasmashell, in a hidden KWin of its own: which wallpaper it gets.

Run by hand (needs kwin_wayland, plasmashell, kscreen-doctor, spectacle and Pillow):

  scripts/test-new-screen-live.py

"Unplugged" is the second output switched off. The layout script is run as nizho-panels runs it when a screen
comes. Results are of this computer's Plasma, not of the image: the moving wallpaper's plugin is not used here.
"""
import importlib.util
import json
import os
import subprocess
import sys
import time
from pathlib import Path

from PIL import Image, ImageChops

sys.dont_write_bytecode = True
HERE = Path(__file__).resolve().parent
ROOT = HERE.parent
_spec = importlib.util.spec_from_file_location("live", HERE / "test-crest-live.py")
live = importlib.util.module_from_spec(_spec)
_spec.loader.exec_module(live)
check = live.check
GROUP = "['Wallpaper','org.kde.image','General']"


def run(picture, own):
    s = live.Session(2)
    try:
        def output(what):
            subprocess.run(["kscreen-doctor", "output.Virtual-1." + what], env=dict(s.env, KSCREEN_BACKEND="kwayland", KSCREEN_BACKEND_INPROCESS="1"),
                           capture_output=True, timeout=30, check=True)
            time.sleep(3)

        def script(js):
            return s.gdbus("org.kde.plasmashell", "/PlasmaShell", "org.kde.PlasmaShell.evaluateScript", js)

        def desks():
            said = script("var a=[];desktops().forEach(function(d){if(d.screen<0)return;d.currentConfigGroup=" + GROUP +
                          ";a[d.screen]=[d.wallpaperPlugin,String(d.readConfig('Image',''))]});print(JSON.stringify(a))")
            return json.loads(said[said.index("["):said.rindex("]") + 1])

        def screens_coming():
            script("var nizhoKeepPanels = true; " + (ROOT / "system/nizho-layout.js").read_text())
            time.sleep(3)

        def same_pictures(name):
            to = os.path.join(s.home, name + ".png")
            subprocess.run(["spectacle", "-b", "-n", "-f", "-o", to], env=s.env, capture_output=True, timeout=30)
            whole = Image.open(to).convert("RGB")
            # the middle of each screen: no bar, no widget
            one, two = whole.crop((200, 200, 1720, 900)), whole.crop((2120, 200, 3640, 900))
            return ImageChops.difference(one, two).getbbox() is None

        output("disable")
        log = open(os.path.join(s.home, "plasmashell.out"), "w")
        # without it this session has no activity, and Plasma makes no desktop
        s.procs.append(subprocess.Popen(["/usr/lib/kactivitymanagerd"], env=s.env, stdout=log, stderr=log))
        time.sleep(2)
        s.procs.append(subprocess.Popen(["plasmashell", "--no-respawn"], env=s.env, stdout=log, stderr=log))
        for _ in range(80):
            try:
                if "PlasmaShell" in s.gdbus("org.kde.plasmashell", "/PlasmaShell", "org.freedesktop.DBus.Introspectable.Introspect"):
                    break
            except Exception:
                pass
            time.sleep(0.5)
        time.sleep(3)
        chosen = "file://%s" % picture
        script("var d=desktops()[0];d.wallpaperPlugin='org.kde.image';d.currentConfigGroup=%s;d.writeConfig('Image','%s');d.reloadConfig()" % (GROUP, chosen))

        output("enable")
        check(desks()[1] == ["org.kde.image", ""], "a screen seen for the first time has no picture of its own: %s" % desks())
        check(not same_pictures("plain"), "and does not show the first screen's")
        screens_coming()
        check(desks()[1] == ["org.kde.image", chosen], "after the layout script it has the main screen's: %s" % desks())
        check(same_pictures("taken"), "the two screens show the same pixels")
        output("disable")
        output("enable")
        screens_coming()
        check(desks()[1] == ["org.kde.image", chosen] and same_pictures("again"), "plugged in again: the same")

        mine = "file://%s" % own
        script("var a=desktops();for(var i=0;i<a.length;i++){var d=a[i];if(d.screen==1){d.currentConfigGroup=%s;d.writeConfig('Image','%s');d.reloadConfig()}}" % (GROUP, mine))
        screens_coming()
        output("disable")
        output("enable")
        screens_coming()
        check(desks()[1] == ["org.kde.image", mine] and desks()[0] == ["org.kde.image", chosen], "a picture chosen for that screen stays: %s" % desks())

        # the moving wallpaper's settings go along whole (its plugin need not be there for that)
        moving = "['Wallpaper','com.github.zzag.dynamic','General']"
        keys = "['Image','NizhoDefault','FillMode','AutoDetectLocation','ManualLatitude','ManualLongitude']"
        script("var a=desktops();for(var i=0;i<a.length;i++){var d=a[i];if(d.screen==0){d.wallpaperPlugin='com.github.zzag.dynamic';d.currentConfigGroup=%s;"
               "d.writeConfig('Image','%s');d.writeConfig('NizhoDefault','%s');d.writeConfig('FillMode',2);d.writeConfig('AutoDetectLocation',false);"
               "d.writeConfig('ManualLatitude',-33.87);d.writeConfig('ManualLongitude',151.21)}else if(d.screen==1){d.currentConfigGroup=%s;d.writeConfig('Image','')}}"
               % (moving, chosen, chosen, GROUP))
        screens_coming()
        said = script("var a=[];desktops().forEach(function(d){if(d.screen<0)return;d.currentConfigGroup=%s;"
                      "a[d.screen]=[d.wallpaperPlugin].concat(%s.map(function(k){return String(d.readConfig(k,''))}))});print(JSON.stringify(a))" % (moving, keys))
        got = json.loads(said[said.index("["):said.rindex("]") + 1])
        check(got[1] == got[0] and got[0][1] == chosen and got[0][5] == "-33.87", "the moving wallpaper's settings too: %s" % got[1])
    finally:
        s.close()


pictures = ROOT / "desktop/wallpapers"
for look, other in (("light", "dark"), ("dark", "light")):
    print("== main screen: ribbon-%s" % look)
    run(pictures / ("ribbon-%s.png" % look), pictures / ("ribbon-%s.png" % other))
print("%d failed" % len(live.fails))
sys.exit(1 if live.fails else 0)
