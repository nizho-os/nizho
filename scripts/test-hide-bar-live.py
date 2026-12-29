#!/usr/bin/env python3
"""The top bar that hides, with a real Plasma panel, Crest and the dots, in a hidden KWin session.

  scripts/test-hide-bar-live.py EDGE CREST/nizho-crest DOTS/nizho-privacy-dots [--only choice|push|screens|half] [--pictures DIR]

The builds are the ones test-crest-bar-live.py takes, and so is the session: its own home, runtime
directory and bus, nothing on a real screen, only what it started is stopped. Results are of this
computer's KWin and Plasma, not of the image.

choice   the choice about hiding (the files Settings leaves), 60 changes, a change made in Plasma's
         own settings, the layout script again, plasmashell started again
push     a push at the top edge while nothing plays, and what does not open anything
screens  two screens, a bar added while hidden, a screen switched off and on again
"""
import importlib.util
import os
import re
import shutil
import subprocess
import sys
import time
from pathlib import Path

HERE = Path(__file__).resolve().parent
ROOT = HERE.parent
sys.dont_write_bytecode = True
_spec = importlib.util.spec_from_file_location("crest_bar_live", HERE / "test-crest-bar-live.py")
bar = importlib.util.module_from_spec(_spec)
_spec.loader.exec_module(bar)
live, check, Desk = bar.live, bar.check, bar.Desk

WORDS = {"shown": "none", "hidden": "dodgewindows"}


def ask(s, what, serial=[0]):
    """What Settings leaves: a file whose name is the choice, taking the place of older ones."""
    d = Path(s.env["XDG_CONFIG_HOME"], "nizho-bar")
    d.mkdir(parents=True, exist_ok=True)
    serial[0] = max(serial[0] + 1, int(time.time() * 1000))
    name = "all-%d-%s" % (serial[0], what)
    (d / name).write_text("")
    for f in d.iterdir():
        if f.name != name and f.name.startswith(("all-", "screen-")):
            f.unlink()


def said(s, screen="Virtual-0"):
    """What the bar of a screen says is in use."""
    try:
        return Path(s.rt, "nizho-bar", "is-" + screen).read_text()
    except OSError:
        return None


def shell(s):
    return [p for p in s.procs if p.args[0] == "plasmashell"][-1]


def hiding(s):
    return s.script("panels().forEach(function(p){if(p.location=='top')print(p.hiding+' ')})")


def shot(s, to, name):
    if to:
        bar.shot(s, os.path.join(to, name + ".png"))


def start_shell(s):
    s.spawn("plasmashell", "plasmashell", "--no-respawn")
    s.until(lambda: "PlasmaShell" in s.gdbus("org.kde.plasmashell", "/PlasmaShell", "org.freedesktop.DBus.Introspectable.Introspect"), 40)


def choice_checks(edge):
    s = Desk(edge)
    try:
        s.plasma("none")
        check(bool(s.until(lambda: said(s) == "none", 10)), "the bar says it is always shown (%s)" % said(s))
        w = s.window("max")
        time.sleep(1)
        done = 0
        for i in range(60):
            want = "hidden" if i % 2 == 0 else "shown"
            ask(s, want)
            ok = s.until(lambda: said(s) == WORDS[want] and s.hidden()[0] == (want == "hidden"), 5)
            if not ok or shell(s).poll() is not None:
                print("      change %d to %s: said %s, bar %s, plasmashell %s" % (i, want, said(s), s.bars(), shell(s).poll()))
                break
            done += 1
        check(done == 60 and shell(s).poll() is None, "60 changes in a row, each taken up, plasmashell still the same one (%d)" % done)

        ask(s, "hidden")
        s.until(lambda: said(s) == "dodgewindows", 5)
        # as Plasma's own panel settings would: another of its four ways
        s.script("panels()[0].hiding='autohide'")
        check(bool(s.until(lambda: said(s) == "autohide", 5)), "a change made in Plasma is said as it is (%s)" % said(s))
        time.sleep(2)
        check("autohide" in hiding(s), "and the old choice does not come back over it (%s)" % hiding(s))
        layout = (ROOT / "system/nizho-layout.js").read_text()
        s.script("var nizhoKeepPanels = true; " + layout)
        time.sleep(2)
        check(shell(s).poll() is None and "autohide" in hiding(s), "the layout script again, as at sign-in: kept (%s)" % hiding(s))

        # sign out and in: Plasma writes its settings some seconds after a change
        ask(s, "hidden")
        check(bool(s.until(lambda: said(s) == "dodgewindows", 5)), "hidden again")
        time.sleep(12)
        for again in range(2):
            s.stop(shell(s))
            shutil.rmtree(os.path.join(s.rt, "nizho-bar"), ignore_errors=True)
            start_shell(s)
            check(bool(s.until(lambda: said(s) == "dodgewindows", 30)) and bool(s.until(lambda: s.hidden()[0], 8)),
                  "plasmashell started again (%d): the choice is kept (%s, %s)" % (again + 1, said(s), s.bars()))
            time.sleep(2)
        s.script("panels()[0].hiding='none'")
        s.until(lambda: said(s) == "none", 5)
        time.sleep(12)
        s.stop(shell(s))
        start_shell(s)
        time.sleep(6)
        check(said(s) == "none" and "none" in hiding(s), "set in Plasma, started again: still Plasma's choice (%s, %s)" % (said(s), hiding(s)))
    finally:
        s.close()


def place(s, x, y, width, height):
    """Put the test window where a snap or a drag would."""
    js = os.path.join(s.home, "place.js")
    Path(js).write_text("workspace.windowList().forEach(function(w){if(w.caption=='cover')w.frameGeometry={x:%d,y:%d,width:%d,height:%d}})"
                        % (x, y, width, height))
    s.gdbus("org.kde.KWin", "/Scripting", "org.kde.kwin.Scripting.unloadScript", "nizho-place")
    n = s.gdbus("org.kde.KWin", "/Scripting", "org.kde.kwin.Scripting.loadScript", js, "nizho-place").strip("(), ")
    s.gdbus("org.kde.KWin", "/Scripting/Script" + n, "org.kde.kwin.Script.run")
    time.sleep(2)


def half_checks(edge):
    """What Settings says of "Hidden": the bar goes only while a window fills the screen (maximised or full screen)."""
    s = Desk(edge)
    try:
        s.plasma("none")
        ask(s, "hidden")
        check(bool(s.until(lambda: said(s) == "dodgewindows", 10)) and not s.hidden()[0], "hidden chosen, no window: the bar is there (%s)" % s.bars())
        w = s.window("low")
        place(s, 480, 300, 960, 500)
        check(not s.hidden()[0], "a window away from the top: the bar stays (%s)" % s.bars())
        place(s, 0, 0, 960, 1080)
        time.sleep(2)
        check(not s.hidden()[0], "a window on the left half of the screen: the bar stays (%s)" % s.bars())
        place(s, 480, 0, 960, 500)
        time.sleep(2)
        check(not s.hidden()[0], "a small window at the top: the bar stays (%s)" % s.bars())
        check(said(s) == "dodgewindows", "and the bar still says hidden is chosen (%s)" % said(s))
        s.stop(w)
        for how, name in (("max", "maximised"), ("full", "full screen")):
            w = s.window(how)
            check(bool(s.until(lambda: s.hidden()[0], 5)), "a %s window: the bar goes (%s)" % (name, s.bars()))
            s.stop(w)
            check(bool(s.until(lambda: not s.hidden()[0], 5)), "closed again: the bar is back (%s)" % s.bars())
        check(shell(s).poll() is None and said(s) == "dodgewindows", "plasmashell still the same one, hidden still chosen (%s)" % said(s))
    finally:
        s.close()


def screens_checks(edge):
    s = Desk(edge, outputs=2)
    try:
        s.plasma("none", screens=2)
        both = lambda word: said(s, "Virtual-0") == word and said(s, "Virtual-1") == word
        check(bool(s.until(lambda: both("none"), 10)), "two screens: both bars say shown")
        ask(s, "hidden")
        check(bool(s.until(lambda: both("dodgewindows"), 5)), "one choice, both bars (%s, %s)" % (said(s), said(s, "Virtual-1")))
        # a bar that comes later on a screen, the way nizho-panels adds one, while the choice is hidden
        s.script("panels().forEach(function(p){if(screenGeometry(p.screen).x>0)p.remove()})")
        os.unlink(os.path.join(s.rt, "nizho-bar", "is-Virtual-1"))
        time.sleep(1)
        s.script("var b=new Panel;b.screen=1;b.location='top';b.height=36;b.addWidget('org.nizho.statuspill')")
        check(bool(s.until(lambda: said(s, "Virtual-1") == "dodgewindows", 10)), "a new bar takes the choice (%s)" % said(s, "Virtual-1"))
        # a screen switched off and on again while the bar is hidden
        env = dict(s.env, KSCREEN_BACKEND="kwayland", KSCREEN_BACKEND_INPROCESS="1")
        for what in ("disable", "enable", "disable", "enable"):
            r = subprocess.run(["kscreen-doctor", "output.Virtual-1." + what], env=env, capture_output=True, text=True, timeout=20)
            time.sleep(4)
            print("      %s Virtual-1: exit %d, KWin's bars %s" % (what, r.returncode, s.bars()))
        check(shell(s).poll() is None and bool(s.until(lambda: said(s, "Virtual-1") == "dodgewindows" and said(s) == "dodgewindows", 10))
              and "none none" in hiding(s), "a screen off and on, twice: hidden still chosen on both, no window so both there, no crash (%s)" % hiding(s))
        ask(s, "shown")
        check(bool(s.until(lambda: both("none"), 5)), "and shown again on both (%s, %s)" % (said(s), said(s, "Virtual-1")))
    finally:
        s.close()


def edge_hold(s, y, seconds, x=960):
    """The pointer comes to (x, y) and stays, moving along as a hand does."""
    s.hand("Move", x, 300)
    s.hand("Move", x, y)
    end = time.monotonic() + seconds
    while time.monotonic() < end:
        s.hand("Move", x + 1, y)
        s.hand("Move", x, y)


def push_checks(edge, crest, dots, to):
    s = Desk(edge)
    try:
        bar.start_dots(s, dots)
        s.plasma("none")
        s.start_crest(crest)
        check(bool(s.until(lambda: bar.prop(s, bar.DOTS, "Bars") == ["Virtual-0"], 8)), "the dots know the bar of this screen")
        ask(s, "hidden")
        w = s.window("max")
        check(bool(s.until(lambda: s.hidden() == (True, False), 8)) and bar.prop(s, bar.CREST, "TakesPush") is True,
              "nothing chosen for Crest, bar hidden: the edge is Crest's (%s)" % s.bars())
        time.sleep(1)
        shot(s, to, "1-bar-hidden-nothing-plays")

        pushes = lambda: len([e for e in s.events() if e["ev"] == "push"])
        gone = lambda: s.until(lambda: not live.tab_shown(s) and not s.panel_open(), 7)

        def away():
            s.hand("Move", 200, 800)
            if s.panel_open():
                s.test("Toggle")
            gone()
            time.sleep(0.3)

        n = pushes()
        edge_hold(s, 4, 0.5)
        time.sleep(0.3)
        check(pushes() == n, "4 px from the edge is no push")
        away()
        s.hand("Move", 960, 300)
        s.hand("Move", 960, 0)
        s.hand("Move", 960, 300)
        time.sleep(0.5)
        check(pushes() == n, "a touch of the edge that does not stay is no push")
        edge_hold(s, 2, 0.3)
        check(bool(s.until(lambda: pushes() == n + 1 and live.tab_shown(s), 1)) and s.hidden()[0],
              "2 px from the edge, held: the small tab comes, the bar stays hidden")
        s.hand("Move", 200, 800)
        time.sleep(1.0)
        check(not live.tab_shown(s) and not s.panel_open(), "moved away at once: the tab goes, nothing opens")

        away()
        s.hand("Move", 960, 300)
        start = time.monotonic()
        s.hand("Move", 960, 0)
        seen = s.until(lambda: live.tab_shown(s), 2)
        came = time.monotonic() - start
        opened = s.until(s.panel_open, 2)
        then = time.monotonic() - start - came
        check(bool(seen) and bool(opened) and 0.12 <= came <= 0.45 and 0.2 <= then <= 0.7,
              "held: tab after %.0f ms, the panel %.0f ms later" % (came * 1000, then * 1000))
        time.sleep(1.2)
        shot(s, to, "3-opened")
        s.hand("Move", 200, 800)
        check(bool(s.until(lambda: not s.panel_open() and not live.tab_shown(s), 3)), "the pointer leaves the panel: all closed")

        # a picture of the small tab, before its 300 ms are over
        away()
        s.hand("Move", 960, 300)
        s.test("Push", "Virtual-0")
        time.sleep(1.0)
        shot(s, to, "2-small-tab")
        away()

        n = pushes()
        s.hand("Move", 960, 300)
        s.hand("Button", "true")
        edge_hold_down = time.monotonic() + 0.6
        s.hand("Move", 960, 0)
        while time.monotonic() < edge_hold_down:
            s.hand("Move", 961, 0)
            s.hand("Move", 960, 0)
        check(pushes() == n and not live.tab_shown(s), "with a button held: nothing")
        s.hand("Button", "false")
        away()

        full = s.window("full")
        time.sleep(2)
        n = pushes()
        edge_hold(s, 0, 0.6)
        time.sleep(0.4)
        check(pushes() == n and not live.tab_shown(s) and not s.panel_open(), "over a full screen video or game: nothing by itself")
        # the same while something plays, as with a film
        film = live.player(s, "film", length=200000000, status="Playing")
        time.sleep(1.5)
        n = pushes()
        edge_hold(s, 0, 0.8)
        time.sleep(0.6)
        check(pushes() == n and not live.tab_shown(s) and not s.panel_open(), "over a full screen film that plays: nothing by itself")
        film.kill()
        s.stop(full)
        time.sleep(1)
        away()

        # the keyboard: the shortcut's own way
        s.test("Toggle")
        check(bool(s.until(s.panel_open, 3)), "the Crest shortcut opens the panel while nothing plays")
        s.test("Toggle")
        check(bool(s.until(lambda: not s.panel_open(), 3)), "and closes it")
        away()

        # "Show top bar" in the panel
        def click(x, y):
            s.hand("Move", x, y)
            s.hand("Button", "true")
            s.hand("Button", "false")
        s.toggle_and_settle()
        time.sleep(0.5)
        click(1288, 315)
        check(bool(s.until(lambda: said(s) == "none" and not s.hidden()[0], 5)), "Show top bar: the bar is there (%s, %s)" % (said(s), s.bars()))
        time.sleep(0.8)
        click(1288, 315 + 36)
        check(bool(s.until(lambda: said(s) == "dodgewindows" and s.hidden()[0], 6)), "Hide top bar: hidden again (%s, %s)" % (said(s), s.bars()))
        away()

        # with "only while something plays", and something playing
        p = live.player(s, "one", length=200000000, status="Playing")
        check(bool(s.until(lambda: live.tab_shown(s), 5)), "something plays: its tab is there by itself")
        time.sleep(1)
        edge_hold(s, 0, 0.3)
        s.hand("Move", 200, 800)
        time.sleep(1.5)
        check(live.tab_shown(s) and s.hidden()[0], "a push and away: the music's tab stays")
        edge_hold(s, 0, 0.3)
        s.hand("Move", 960, 12)
        check(bool(s.until(s.panel_open, 2)), "held on it: the panel")
        s.hand("Move", 200, 800)
        check(bool(s.until(lambda: not s.panel_open(), 3)) and bool(s.until(lambda: live.tab_shown(s), 2)), "left: the music's tab again")
        p.kill()
        gone()

        # less motion
        kg = Path(s.env["XDG_CONFIG_HOME"], "kdeglobals")
        had = kg.read_text() if kg.exists() else ""
        kg.write_text(had + "\n[KDE]\nAnimationDurationFactor=0\n")
        s.start_crest(crest)
        time.sleep(2)
        n = len(s.events())
        edge_hold(s, 0, 0.3)
        s.until(s.panel_open, 2)
        time.sleep(1)
        labels = [e["label"] for e in s.events()[n:] if e["ev"] == "begin"]
        check(bool(labels) and set(labels) <= {"fade-in", "fade-out"}, "less motion: only fades, no movement (%s)" % labels)
        away()

        warn = [e for e in s.events() if e["ev"] in ("qt-warning", "qt-error", "qml-error") and not any(n in e.get("msg", "") for n in live.NOT_HERE)]
        check(not warn, "no Qt or QML warnings (%s)" % (warn[0] if warn else "none"))
        s.stop_crest()
        check(bool(s.until(lambda: s.hidden() == (True, True), 3)), "Crest is not running: the edge is Plasma's again")
        edge_hold(s, 0, 0.5)
        check(bool(s.until(lambda: not s.hidden()[0], 2)), "and a push brings the bar")
        check(shell(s).poll() is None, "plasmashell is still the same one")
    finally:
        s.close()


def main():
    args = sys.argv[1:]
    opt = {}
    for name in ("--only", "--pictures"):
        if name in args:
            i = args.index(name)
            opt[name] = args[i + 1]
            del args[i:i + 2]
    if not args:
        return live.skip("built EDGE, CREST and DOTS (see the top of this file)")
    if len(args) != 3 or not os.path.exists(os.path.join(args[0], "nizho-test-hand.so")):
        print(__doc__)
        return 2
    missing = [t for t in ("kwin_wayland", "dbus-daemon", "gdbus", "plasmashell", "qml6") if not shutil.which(t)]
    if missing:
        return live.skip(", ".join(missing))
    real_bus = "/run/user/%d/bus" % os.getuid()
    had_bus = os.stat(real_bus).st_ino if os.path.exists(real_bus) else None
    edge, crest, dots = [os.path.abspath(a) for a in args]
    only = opt.get("--only")
    for name, run in (("choice", lambda: choice_checks(edge)), ("push", lambda: push_checks(edge, crest, dots, opt.get("--pictures"))),
                      ("screens", lambda: screens_checks(edge)), ("half", lambda: half_checks(edge))):
        if only in (None, name):
            print("-- " + name)
            run()
    check((os.stat(real_bus).st_ino if os.path.exists(real_bus) else None) == had_bus, "the real session's bus is untouched")
    print("%d failure(s)" % len(live.fails))
    return 1 if live.fails else 0


if __name__ == "__main__":
    sys.exit(main())
