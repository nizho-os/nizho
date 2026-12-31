#!/usr/bin/env python3
"""The number of unread notifications in Crest, with a real plasmashell, in a hidden KWin session.

  scripts/test-crest-notes.py EDGE CREST/nizho-crest [--pictures DIR]

Run by hand, as test-crest-bar-live.py: it needs kwin_wayland, plasmashell and two builds, which no step of the checks
workflow has. What quick settings hand over and what Home shows are tested there without
them (tst_menu_backend.qml, tst_home.qml).
The builds are the ones test-crest-bar-live.py takes, and so is the session: its own home, runtime directory and bus,
nothing on a real screen, only what it started is stopped. A real panel holds the tray with KDE's notifications entry
(the pop-ups live in it) and quick settings of this tree. Crest runs without its test bus, so it takes the number from
plasmashell alone, as in the image. Results are of this computer's KWin and Plasma, not of the image.
"""
import importlib.util
import os
import shutil
import sys
import time
from pathlib import Path

HERE = Path(__file__).resolve().parent
ROOT = HERE.parent
sys.dont_write_bytecode = True
_spec = importlib.util.spec_from_file_location("crest_bar_live", HERE / "test-crest-bar-live.py")
bar = importlib.util.module_from_spec(_spec)
_spec.loader.exec_module(bar)
live, check = bar.live, bar.check

ITEM = "org.kde.plasma.notifications"
LAYOUT = """panels().forEach(function (p) { p.remove() });
for (var n = 0; n < screenCount; n++) {
    var b = new Panel; b.screen = n; b.location = 'top'; b.height = 36; b.floating = false;
    if (n === 0) {
        var tray = b.addWidget('org.kde.plasma.systemtray'), id = tray.readConfig('SystrayContainmentId', ''), box = id !== '' ? desktopById(id) : tray;
        box.currentConfigGroup = ['General'];
        box.writeConfig('knownItems', ['%s']); box.writeConfig('extraItems', ['%s']);
    }
    b.addWidget('org.nizho.quicksettings');
}
print(panels().length)""" % (ITEM, ITEM)
BELL = (1270, 294)      # Notifications on Home at 1920 px, no battery, below a bar of 36 px
QUIET = "import QtQuick\nimport \"file://%s\" as B\nItem { B.Quiet { id: q } Timer { interval: 1500; running: true; onTriggered: { q.toggle(); again.start() } } Timer { id: again; interval: 500; onTriggered: Qt.quit() } }\n"


def run(edge, crest, pictures):
    s = bar.Desk(edge, outputs=2)
    try:
        applet = Path(s.env["XDG_DATA_HOME"], "plasma/plasmoids/org.nizho.quicksettings")
        shutil.copytree(ROOT / "desktop/plasma-quicksettings", applet)

        def start_shell():
            p = s.spawn("plasmashell", "plasmashell", "--no-respawn")
            s.until(lambda: "PlasmaShell" in s.gdbus("org.kde.plasmashell", "/PlasmaShell", "org.freedesktop.DBus.Introspectable.Introspect"), 40)
            time.sleep(3)
            return p

        def start_crest():
            s.stop_crest()
            s.log = os.path.join(s.home, "crest-%d.log" % time.monotonic_ns())
            s.crest = bar.subprocess.Popen([crest, "--trace", "--idle", "hidden"], env=dict(s.env, LIBGL_ALWAYS_SOFTWARE="1"),
                                           stdout=bar.subprocess.DEVNULL, stderr=open(s.log, "w"))
            s.procs.append(s.crest)
            s.wait(lambda e: e["ev"] == "start", 10)

        def said():
            return [e["count"] for e in s.events() if e["ev"] == "notes"]

        def becomes(n, text, seconds=12):
            s.until(lambda: said()[-1:] == [n], seconds)
            check(said()[-1:] == [n], "%s: %d (told: %s)" % (text, n, said()[-4:]))

        def notify(*titles):
            for t in titles:
                s.gdbus("org.freedesktop.Notifications", "/org/freedesktop/Notifications", "org.freedesktop.Notifications.Notify",
                        "Test", "0", "", t, "A made-up line", "[]", "{}", "700")

        def picture(name):
            if pictures:
                bar.shot(s, os.path.join(pictures, name + ".png"))

        start_crest()
        time.sleep(1)
        check(said() == [], "without quick settings no number is known")
        s.gdbus(live.BUS[live.BRAND], "/Crest", live.BUS[live.BRAND] + ".Notifications", "7")
        check(said() == [] and bool(s.wait(lambda e: e["ev"] == "caller-refused", 3)), "another program is not listened to")

        shell = start_shell()
        made = s.script(LAYOUT)
        check("2" in made, "two bars %s" % made)
        becomes(0, "quick settings is there and nothing came yet", 20)
        notify("One", "Two", "Three")
        becomes(3, "three came and their pop-ups are gone")
        notify(*["Number %d" % n for n in range(22)])
        becomes(25, "more than the menu's list holds", 40)

        s.hand("Move", 900, 700)
        time.sleep(1)
        s.push()
        time.sleep(1)
        s.click(960, 50)       # the tab opens the panel
        time.sleep(2)
        picture("open")
        s.click(*BELL)
        becomes(0, "a click on the number opened the list")
        time.sleep(1.5)
        picture("list")
        notify("While the list is open")
        time.sleep(3)
        s.click(387, 65)
        becomes(0, "Clear all")
        s.click(300, 800)
        time.sleep(1)

        quiet = os.path.join(s.home, "quiet.qml")
        Path(quiet).write_text(QUIET % (ROOT / "desktop/plasma-quicksettings/contents/ui/backend"))
        s.spawn("quiet", shutil.which("qml6") or "/usr/lib/qt6/bin/qml", quiet).wait(20)
        on = Path(s.env["XDG_CONFIG_HOME"], "plasmanotifyrc")
        check(on.exists() and "Until" in on.read_text(), "Do Not Disturb is on")
        notify("Quiet one", "Quiet two")
        becomes(2, "two came in Do Not Disturb, where no pop-up shows")
        before = len(said())
        time.sleep(4)
        check(len(said()) == before, "nothing is told while nothing changes")

        start_crest()
        becomes(2, "Crest started again")
        s.stop(shell)
        becomes(-1, "plasmashell is gone: not known, which is not none")
        wrong = [x for x in s.out("plasmashell").splitlines() if "quicksettings" in x and ("rror" in x or "is not" in x)]
        check(not wrong, "no errors in quick settings %s" % wrong[:3])
    finally:
        s.close()


def main():
    missing = [t for t in ("kwin_wayland", "plasmashell", "dbus-daemon", "gdbus") if not shutil.which(t)]
    if missing or len(sys.argv) < 3:
        print("SKIP: needs " + ", ".join(missing or ["the two builds"]))
        return 0
    pictures = sys.argv[sys.argv.index("--pictures") + 1] if "--pictures" in sys.argv else None
    run(os.path.abspath(sys.argv[1]), os.path.abspath(sys.argv[2]), pictures)
    print("FAILED: %d" % len(live.fails) if live.fails else "all checks passed")
    return 1 if live.fails else 0


if __name__ == "__main__":
    sys.exit(main())
