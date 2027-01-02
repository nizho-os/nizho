#!/usr/bin/env python3
"""Check nizho-dock-switch offline, with a stand-in systemctl and kwriteconfig6.

    python3 -I scripts/test-dock-switch.py

Covers: both directions, pins carried over (only ids that resolve to an installed .desktop file, order kept),
running the same switch twice, rollback when the new dock will not start, the crash fallback (marker, saved choice
untouched, at most once per sign-in, never back to Ribbon), the lock, the sign-in condition, and restarts after a
change of settings against the start limits written in the units. test-dock-live.py has the same with a real systemd.
"""
import json
import os
import re
import stat
import subprocess
import tempfile
import threading
import time
import unittest
from pathlib import Path

SCRIPT = Path(__file__).resolve().parent.parent / "system" / "nizho-dock-switch"
UNITS = Path(__file__).resolve().parent.parent / "desktop" / "nizho-ribbon-dock"
LIMITS = {u: int(re.search(r"^StartLimitBurst=(\d+)$", (UNITS / u).read_text(), re.M).group(1))
          for u in ("nizho-ribbon-dock.service", "nizho-crystal-dock.service")}

FAKE_SYSTEMCTL = r'''#!/usr/bin/env python3
import json, os, subprocess, sys
st_path = os.environ["FAKE_STATE"]
st = json.load(open(st_path))
args = [a for a in sys.argv[1:] if a not in ("--user", "--no-block")]
cmd, unit = args[0], (args[1] if len(args) > 1 else "")
def save(): json.dump(st, open(st_path, "w"))
active = st.setdefault("active", {}); masked = st.setdefault("masked", {}); starts = st.setdefault("starts", {})
def limited(unit):   # as systemd: every start since the last reset-failed counts, wanted or not
    starts[unit] = starts.get(unit, 0) + 1
    return starts[unit] > json.loads(os.environ["LIMITS"])[unit]
if cmd == "is-active":
    print("active" if active.get(unit) else "inactive"); sys.exit(0 if active.get(unit) else 3)
if cmd == "stop": active[unit] = False
elif cmd == "mask": masked[unit] = True
elif cmd == "unmask": masked[unit] = False
elif cmd == "reset-failed":
    for u in args[1:]: starts[u] = 0
elif cmd == "show": print(st.get("session", "")); sys.exit(0)
elif cmd == "restart":   # nizho-dock-restart.service, without its wait
    sys.exit(subprocess.run([os.environ["SWITCH"], "restart-now"]).returncode)
elif cmd == "try-restart":
    for u in args[1:]:
        if active.get(u): active[u] = not limited(u); st.setdefault("log", []).append(["restart", u, active[u]])
elif cmd == "start" and "fallback" in unit:
    save(); sys.exit(subprocess.run([os.environ["SWITCH"], "classic", "--fallback"]).returncode)
elif cmd == "start":
    which = "ribbon" if "ribbon" in unit else "classic"
    ok = not masked.get(unit) and unit not in st.get("fail", [])
    ok = ok and not limited(unit)
    if ok:   # the unit's ExecCondition
        ok = subprocess.run([os.environ["SWITCH"], "should-run", which]).returncode == 0
    active[unit] = ok
    st.setdefault("log", []).append(["start", unit, ok])
save()
'''
FAKE_KWRITE = r'''#!/usr/bin/env python3
import sys, re
a = sys.argv[1:]
f, key, val = a[a.index("--file") + 1], a[a.index("--key") + 1], a[-1]
try: text = open(f).read()
except FileNotFoundError: text = "[General]\n"
if re.search(rf"^{key}=", text, re.M): text = re.sub(rf"^{key}=.*$", lambda _: f'{key}={val}', text, flags=re.M)
else: text += f"{key}={val}\n"
open(f, "w").write(text)
'''


class DockSwitch(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory(prefix="nizho-switch-test-")
        self.addCleanup(self.tmp.cleanup)
        r = self.root = Path(self.tmp.name)
        self.home, self.run, self.data, self.state = r / "home", r / "run", r / "data", r / "state"
        for d in (self.home / ".config/crystal-dock/KDE", self.run, self.data / "applications", self.state, r / "bin"):
            d.mkdir(parents=True)
        for app in ("org.kde.dolphin", "org.mozilla.firefox", "org.kde.konsole", "org.nizho.capsule", "org.nizho.settings"):
            (self.data / "applications" / f"{app}.desktop").write_text("[Desktop Entry]\n")
        self.panel = self.home / ".config/crystal-dock/KDE/panel_1.conf"
        self.panel.write_text('[General]\nlaunchers="org.kde.dolphin;gone.app;org.mozilla.firefox;org.kde.dolphin;org.nizho.capsule"\n')
        self.fake = r / "fake.json"
        self.fake.write_text(json.dumps({}))
        for name, body in (("systemctl", FAKE_SYSTEMCTL), ("kwriteconfig6", FAKE_KWRITE)):
            p = r / "bin" / name
            p.write_text(body)
            p.chmod(p.stat().st_mode | stat.S_IEXEC)
        self.env = dict(os.environ, HOME=str(self.home), XDG_CONFIG_HOME=str(self.home / ".config"), XDG_STATE_HOME=str(self.state),
                        XDG_RUNTIME_DIR=str(self.run), XDG_DATA_HOME=str(self.data), XDG_DATA_DIRS=str(self.data),
                        PATH=f"{r}/bin:/usr/bin:/bin", FAKE_STATE=str(self.fake), SWITCH=str(SCRIPT), NIZHO_LOCK_WAIT="1")
        self.env["NIZHO_SYSTEMCTL"] = str(r / "bin" / "systemctl")
        self.env["LIMITS"] = json.dumps(LIMITS)

    def sw(self, *args, env=None):
        return subprocess.run(["sh", str(SCRIPT), *args], env=env or self.env, capture_output=True, text=True, timeout=20)

    def fake_state(self):
        return json.loads(self.fake.read_text())

    def set_fail(self, *units):
        st = self.fake_state(); st["fail"] = list(units); self.fake.write_text(json.dumps(st))

    def status(self):
        return dict(l.split("=") for l in self.sw("status").stdout.split())

    def rc_pins(self):
        m = re.search(r"^Pins=(.*)$", (self.home / ".config/nizho-ribbon-dockrc").read_text(), re.M)
        return m.group(1).split(";")

    def test_switch_both_ways_and_status(self):
        self.assertEqual(self.sw("ribbon").returncode, 0)
        self.assertEqual(self.status(), {"choice": "ribbon", "classic_position": "bottom", "classic_size": "normal", "classic_style": "flat", "ribbon_hide": "off", "classic_hide": "off", "running": "ribbon", "fallback": "no"})
        self.assertTrue(self.fake_state()["masked"]["nizho-crystal-dock.service"])
        self.assertEqual(self.sw("classic").returncode, 0)
        self.assertEqual(self.status(), {"choice": "classic", "classic_position": "bottom", "classic_size": "normal", "classic_style": "flat", "ribbon_hide": "off", "classic_hide": "off", "running": "classic", "fallback": "no"})
        st = self.fake_state()
        self.assertTrue(st["masked"]["nizho-ribbon-dock.service"] and not st["masked"]["nizho-crystal-dock.service"])

    def test_only_classic_has_a_position(self):
        self.assertEqual(self.sw("position", "classic", "right").returncode, 0)
        self.assertEqual(self.sw("position", "classic").stdout.strip(), "right")
        for want in ("ribbon", "classic", "ribbon", "classic"):      # switching never touches the choice
            self.assertEqual(self.sw(want).returncode, 0)
            self.assertEqual(self.status()["classic_position"], "right")
        self.assertIn("position=3", self.panel.read_text())   # as kwriteconfig6 writes it
        self.assertNotEqual(self.sw("position", "classic", "top").returncode, 0)
        for place in ("left", "centre", ""):                   # the Ribbon Dock is in the middle, always
            self.assertNotEqual(self.sw("position", "ribbon", *filter(None, [place])).returncode, 0)

    def test_a_saved_corner_of_the_ribbon_becomes_the_middle(self):
        rc = self.home / ".config/nizho-ribbon-dockrc"
        rc.write_text("[General]\nPins=org.kde.konsole\nPosition=Left\nAutoHide=true\n")
        self.assertEqual(self.sw("ribbon").returncode, 0)
        self.assertIn("Position=Centre\n", rc.read_text())
        self.assertIn("AutoHide=true\n", rc.read_text())
        self.assertNotIn("Position", (UNITS / "main.cpp").read_text().split("int main(")[1].split("for (int i = 1")[0], "the dock does not read it either")

    def test_sizes_of_classic(self):
        look = self.panel.with_name("appearance.conf")
        look.write_text("[General]\nminimumIconSize=48\nmaximumIconSize=80\n")
        for size, small, big in (("small", 36, 60), ("large", 60, 100), ("normal", 48, 80)):
            self.assertEqual(small * 80, big * 48, "the proportions of Flat 2D")
            self.assertEqual(self.sw("size", "classic", size).returncode, 0)
            self.assertIn(f"minimumIconSize={small}\nmaximumIconSize={big}\n", look.read_text())
            self.assertEqual((self.sw("size", "classic").stdout.strip(), self.status()["classic_size"]), (size, size))
        self.assertNotEqual(self.sw("size", "classic", "huge").returncode, 0)
        self.assertNotEqual(self.sw("size", "ribbon", "small").returncode, 0)

    def test_styles_of_classic(self):
        look = self.panel.with_name("appearance.conf")
        look.write_text("[General]\npanelStyle=2\nminimumIconSize=36\n")
        self.sw("classic"); pins = self.panel.read_text(); before = self.fake_state().get("log")
        self.assertEqual(self.status()["classic_style"], "flat")
        self.assertEqual(self.sw("style", "classic", "metal").returncode, 0)
        self.assertIn("panelStyle=8", look.read_text()); self.assertIn("minimumIconSize=36", look.read_text())
        self.assertEqual((self.status()["classic_style"], self.sw("style", "classic").stdout.strip()), ("metal", "metal"))
        self.assertEqual((self.panel.read_text(), self.fake_state().get("log")), (pins, before))  # no pin lost, no restart
        self.assertNotEqual(self.sw("style", "classic", "glass").returncode, 0)
        self.assertNotEqual(self.sw("style", "ribbon", "metal").returncode, 0)
        self.assertEqual(self.status()["classic_style"], "metal")
        for other in ("4", "99", "x", ""):       # an old style or a broken file is Flat, as in the dock
            look.write_text(f"[General]\npanelStyle={other}\n"); self.assertEqual(self.status()["classic_style"], "flat", other)

    def test_a_dock_without_our_patches_has_no_styles(self):
        left = self.panel.with_name("left-out.tsv"); left.write_text("dock\tThe dock\n")
        out = self.sw("status", env=dict(self.env, NIZHO_LEFT_OUT=str(left))).stdout
        self.assertIn("classic_style=none\n", out)

    def test_each_dock_hides_on_its_own(self):
        rc = self.home / ".config/nizho-ribbon-dockrc"
        self.assertEqual(self.sw("hide", "ribbon", "on").returncode, 0)
        self.assertIn("AutoHide=true", rc.read_text())
        self.assertEqual((self.status()["ribbon_hide"], self.status()["classic_hide"]), ("on", "off"))
        self.assertEqual(self.sw("hide", "classic", "on").returncode, 0)
        self.assertEqual(self.sw("hide", "ribbon", "off").returncode, 0)
        self.assertIn("AutoHide=false", rc.read_text())
        self.assertIn("visibility=1\nautoHide=true", self.panel.read_text())          # Crystal Dock reads both
        self.assertEqual((self.sw("hide", "ribbon").stdout.strip(), self.sw("hide", "classic").stdout.strip()), ("off", "on"))
        self.assertEqual(self.sw("hide", "classic", "off").returncode, 0)
        self.assertIn("visibility=3\nautoHide=false", self.panel.read_text())         # out of the way of a window over it
        self.assertNotEqual(self.sw("hide", "classic", "maybe").returncode, 0)

    def test_only_installed_pins_cross_over_and_order_is_kept(self):
        self.sw("ribbon")
        self.assertEqual(self.rc_pins(), ["org.kde.dolphin", "org.mozilla.firefox", "org.nizho.capsule"])   # gone.app dropped, no repeat
        (self.home / ".config/nizho-ribbon-dockrc").write_text("[General]\nPins=org.nizho.settings;nothing.here;org.kde.konsole\n")
        self.sw("classic")
        self.assertIn('launchers="org.nizho.settings;org.kde.konsole"', self.panel.read_text())

    def test_the_same_switch_twice_changes_nothing(self):
        self.sw("ribbon"); once = self.fake_state()["active"]
        self.assertEqual(self.sw("ribbon").returncode, 0)
        self.assertEqual(self.fake_state()["active"], once)
        self.assertEqual(self.status()["running"], "ribbon")

    def test_a_dock_that_will_not_start_rolls_back(self):
        self.sw("classic")
        self.set_fail("nizho-ribbon-dock.service")
        r = self.sw("ribbon")
        self.assertEqual(r.returncode, 1)
        self.assertIn("The ribbon dock did not start. The classic dock is on.", r.stderr)
        self.assertEqual(self.status(), {"choice": "classic", "classic_position": "bottom", "classic_size": "normal", "classic_style": "flat", "ribbon_hide": "off", "classic_hide": "off", "running": "classic", "fallback": "no"})

    def test_fallback_keeps_the_choice_runs_once_and_never_goes_back(self):
        self.sw("ribbon")
        r = self.sw("classic", "--fallback")
        self.assertEqual(r.returncode, 0, r.stderr)
        self.assertEqual(self.status(), {"choice": "ribbon", "classic_position": "bottom", "classic_size": "normal", "classic_style": "flat", "ribbon_hide": "off", "classic_hide": "off", "running": "classic", "fallback": "yes"})   # saved choice untouched
        self.assertFalse(self.fake_state()["masked"].get("nizho-ribbon-dock.service"))                 # not masked: next sign-in retries
        starts = len(self.fake_state()["log"])
        self.assertIn("already ran", self.sw("classic", "--fallback").stdout)                           # once per sign-in
        self.assertEqual(len(self.fake_state()["log"]), starts)
        self.assertNotEqual(self.sw("should-run", "ribbon").returncode, 0)                              # no Ribbon in this sign-in
        self.assertEqual(self.sw("should-run", "classic").returncode, 0)
        self.sign_in("the next one")                                          # signed in again at once: the mark is still there
        self.assertEqual(self.sw("should-run", "ribbon").returncode, 0)
        self.assertNotEqual(self.sw("should-run", "classic").returncode, 0)

    def sign_in(self, session):
        st = self.fake_state(); st["session"] = session; self.fake.write_text(json.dumps(st))

    def test_ten_quick_changes_never_use_up_the_start_limit(self):
        for dock, what, values in (("classic", "position", ("left", "right")), ("ribbon", "hide", ("on", "off"))):
            self.assertEqual(self.sw(dock).returncode, 0)
            for i in range(10):
                self.assertEqual(self.sw(what, dock, values[i % 2]).returncode, 0)
                self.assertEqual(self.sw("restart", "--wait").returncode, 0)
            st = self.status()
            self.assertEqual((st["running"], st["fallback"], st[f"{dock}_{what}"]), (dock, "no", values[1]))
        self.assertEqual(len([l for l in self.fake_state()["log"] if l[0] == "restart"]), 20)

    def test_ten_quick_switches_end_with_the_last_one(self):
        for i in range(10):
            self.assertEqual(self.sw(("classic", "ribbon")[i % 2]).returncode, 0)
        self.assertEqual((self.status()["running"], self.status()["choice"]), ("ribbon", "ribbon"))

    def test_a_new_look_restarts_classic_and_leaves_the_ribbon_alone(self):
        self.sw("classic")
        self.assertEqual(self.sw("restart", "classic").returncode, 0)
        self.assertEqual(self.fake_state()["log"][-1], ["restart", "nizho-crystal-dock.service", True])
        self.sw("ribbon"); n = len(self.fake_state()["log"])
        self.assertEqual(self.sw("restart", "classic").returncode, 0)
        self.assertEqual(len(self.fake_state()["log"]), n)

    def test_a_restart_starts_no_dock_that_is_off_and_says_so(self):
        self.assertEqual(self.sw("restart", "--wait").returncode, 1)
        self.assertEqual(self.status()["running"], "none")

    def test_choosing_classic_after_a_fallback_is_kept_and_leaves_its_pins(self):
        self.sw("ribbon"); self.sw("classic", "--fallback")
        self.panel.write_text('[General]\nlaunchers="org.kde.konsole"\n')          # pinned while Classic stood in
        n = len([l for l in self.fake_state()["log"] if l[0] == "restart"])
        self.assertEqual(self.sw("classic").returncode, 0)
        self.assertIn('launchers="org.kde.konsole"', self.panel.read_text())
        self.assertEqual(len([l for l in self.fake_state()["log"] if l[0] == "restart"]), n)
        self.sign_in("the next one")
        self.assertNotEqual(self.sw("should-run", "ribbon").returncode, 0)
        self.assertEqual(self.sw("should-run", "classic").returncode, 0)

    def test_the_restart_unit_is_never_refused_and_the_limits_are_wide_enough(self):
        self.assertIn("StartLimitIntervalSec=0\n", (UNITS / "nizho-dock-restart.service").read_text())
        self.assertIn("StartLimitIntervalSec=180\n", (UNITS / "nizho-ribbon-dock.service").read_text())
        self.assertIn("StartLimitIntervalSec=60\n", (UNITS / "nizho-crystal-dock.service").read_text())

    def test_try_ribbon_again_clears_the_fallback(self):
        self.sw("ribbon"); self.sw("classic", "--fallback")
        self.assertEqual(self.sw("ribbon").returncode, 0)
        self.assertEqual(self.status(), {"choice": "ribbon", "classic_position": "bottom", "classic_size": "normal", "classic_style": "flat", "ribbon_hide": "off", "classic_hide": "off", "running": "ribbon", "fallback": "no"})

    def test_try_ribbon_again_that_fails_leaves_classic_on(self):
        self.sw("ribbon"); self.sw("classic", "--fallback")
        self.set_fail("nizho-ribbon-dock.service")
        r = self.sw("ribbon")
        self.assertEqual(r.returncode, 1)
        self.assertIn("The classic dock is on", r.stderr)
        self.assertEqual(self.status(), {"choice": "ribbon", "classic_position": "bottom", "classic_size": "normal", "classic_style": "flat", "ribbon_hide": "off", "classic_hide": "off", "running": "classic", "fallback": "yes"})
        self.assertFalse(self.fake_state()["masked"].get("nizho-ribbon-dock.service"))      # the next sign-in tries it

    def test_fallback_after_a_failed_switch_by_hand_does_nothing(self):
        self.sw("classic")
        self.assertEqual(self.sw("classic", "--fallback").returncode, 0)
        self.assertEqual(self.status()["fallback"], "no")

    def test_fallback_lets_the_next_ribbon_sign_in_take_the_spaces_out_again(self):
        done = self.home / ".config/nizho/dock-spaces-done"
        self.sw("ribbon"); done.write_text("")
        self.sw("classic", "--fallback")
        self.assertFalse(done.exists())

    def test_picking_classic_by_hand_clears_the_fallback_notice(self):
        self.sw("ribbon"); self.sw("classic", "--fallback")
        self.assertEqual(self.status()["fallback"], "yes")
        self.assertEqual(self.status()["running"], "classic")
        self.assertEqual(self.status()["choice"], "ribbon")          # the fallback never changes the choice
        self.assertEqual(self.sw("classic").returncode, 0)
        self.assertEqual(self.status()["fallback"], "no")
        self.assertEqual(self.status()["choice"], "classic")

    def test_no_runtime_directory_is_an_error_not_a_tmp_fallback(self):
        env = dict(self.env, XDG_RUNTIME_DIR=str(self.run / "missing"))
        r = subprocess.run(["sh", str(SCRIPT), "status"], env=env, capture_output=True, text=True, timeout=30)
        self.assertEqual(r.returncode, 1)
        self.assertIn("no runtime directory", r.stderr)

    def test_a_second_switch_waits_for_the_lock_then_gives_up(self):
        hold = subprocess.Popen(["flock", str(self.run / "nizho-dock-switch.lock"), "sleep", "5"])
        self.addCleanup(hold.kill)
        import time; time.sleep(0.3)
        r = self.sw("ribbon")
        self.assertEqual(r.returncode, 1)
        self.assertIn("another dock switch", r.stderr)

    def test_a_version_without_the_ribbon(self):
        self.assertEqual(self.sw("ribbon").returncode, 0)
        self.assertTrue(self.fake_state()["masked"]["nizho-crystal-dock.service"])
        # The next version comes without it. At sign-in systemd asks for both; Classic's unit is still masked.
        (self.root / "left-out.tsv").write_text("wheel\tx\ty\tz\nribbon-dock\tThe Ribbon Dock\tx\terror\n")
        env = dict(self.env, NIZHO_LEFT_OUT=str(self.root / "left-out.tsv"))
        st = self.fake_state(); st["active"], st["session"] = {}, "next"; self.fake.write_text(json.dumps(st))
        self.assertEqual(self.sw("should-run", "ribbon", env=env).returncode, 1, "it is not started three times first")
        out = dict(l.split("=") for l in self.sw("status", env=env).stdout.split())
        self.assertEqual((out["running"], out["choice"], out["ribbon"]), ("classic", "ribbon", "missing"))
        # Choosing it says why not, and changes nothing.
        done = self.sw("ribbon", env=env)
        self.assertEqual((done.returncode, done.stderr), (1, "This version of Nizho comes without the Ribbon dock.\n"))
        self.assertEqual(dict(l.split("=") for l in self.sw("status", env=env).stdout.split()), out)
        # A later version has it again: the choice counts.
        st = self.fake_state(); st["active"], st["session"] = {}, "later"; self.fake.write_text(json.dumps(st))
        self.assertEqual(self.sw("should-run", "ribbon").returncode, 0)
        self.assertEqual(self.sw("should-run", "classic").returncode, 1)
        self.assertNotIn("ribbon", self.status())

    def new_account(self):
        """What the image puts into a new account's home, as the Containerfile writes it."""
        lines = [l for l in (SCRIPT.parent.parent / "Containerfile").read_text().splitlines() if "/etc/skel/.config/nizho" in l]
        self.assertEqual(len(lines), 1)
        subprocess.run(["sh", "-ec", lines[0].replace("/etc/skel", str(self.home))], check=True)

    def test_a_new_account_starts_with_the_ribbon_at_the_bottom_centre(self):
        self.new_account()
        self.assertTrue((self.home / ".config/nizho/dock-spaces-done").exists())
        for session in ("first", "second"):
            self.sign_in(session)
            self.assertEqual(self.sw("should-run", "ribbon").returncode, 0)
            self.assertNotEqual(self.sw("should-run", "classic").returncode, 0)
        st = self.status()
        self.assertEqual((st["choice"], st["ribbon_hide"]), ("ribbon", "off"))
        self.assertEqual(self.sw("classic").returncode, 0)       # and back to Classic: it stays
        self.sign_in("third")
        self.assertEqual((self.sw("should-run", "ribbon").returncode, self.sw("should-run", "classic").returncode), (1, 0))

    def test_a_new_account_whose_ribbon_never_starts_has_classic(self):
        self.new_account()
        self.sign_in("first")
        self.assertEqual(self.sw("classic", "--fallback").returncode, 0)
        st = self.status()
        self.assertEqual((st["running"], st["choice"], st["fallback"]), ("classic", "ribbon", "yes"))
        self.assertFalse((self.home / ".config/nizho/dock-spaces-done").exists())    # so a new bar has the switcher
        self.sign_in("second")
        self.assertEqual(self.sw("should-run", "ribbon").returncode, 0)

    def test_the_choice_is_never_half_written(self):
        self.sw("ribbon")
        choice = self.home / ".config/nizho/dock"
        before = os.stat(choice).st_ino
        self.sw("classic")
        self.assertNotEqual(os.stat(choice).st_ino, before)      # a new file took its place
        self.assertEqual([p.name for p in choice.parent.iterdir()], ["dock"])

    def test_sign_in_condition(self):
        self.assertNotEqual(self.sw("should-run", "ribbon").returncode, 0)  # an account from before the choice was in every new home: Classic
        self.assertEqual(self.sw("should-run", "classic").returncode, 0)
        self.assertEqual(self.status()["choice"], "classic")
        self.sw("ribbon")
        self.assertEqual(self.sw("should-run", "ribbon").returncode, 0)
        self.assertNotEqual(self.sw("should-run", "classic").returncode, 0)
        self.sw("classic")
        self.assertNotEqual(self.sw("should-run", "ribbon").returncode, 0)
        self.assertEqual(self.sw("should-run", "classic").returncode, 0)

    def sign_in_with_a_bar(self, which, shows_after=None):
        """should-run at sign-in: plasmashell is up, its saved bar has the Nizho name, which shows later or never."""
        (self.home / ".config/plasma-org.kde.plasma.desktop-appletsrc").write_text("plugin=org.nizho.brand\n")
        mark = self.run / "nizho-bar-shown.ini"
        mark.unlink(missing_ok=True)
        st = self.fake_state(); st["active"] = {"plasma-plasmashell.service": True}; self.fake.write_text(json.dumps(st))
        bar = threading.Timer(shows_after, mark.write_text, [""]) if shows_after else None
        if bar:
            bar.start()
        began = time.monotonic()
        code = self.sw("should-run", which).returncode
        return code, time.monotonic() - began

    def test_both_docks_wait_for_the_top_bar(self):
        for which in ("classic", "ribbon"):
            self.sw(which)
            code, took = self.sign_in_with_a_bar(which, shows_after=1.0)
            self.assertEqual(code, 0, which)
            self.assertGreaterEqual(took, 0.9, which + " did not wait for the bar")
            self.assertLess(took, 4, which)

    def test_a_bar_that_never_comes_does_not_keep_the_ribbon_away(self):
        self.sw("ribbon")
        code, took = self.sign_in_with_a_bar("ribbon")
        self.assertEqual(code, 0)
        self.assertTrue(7 < took < 14, took)


if __name__ == "__main__":
    unittest.main()
