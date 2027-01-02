#!/usr/bin/env python3
"""Tests system/nizho-layout.js's step for the top bar menu against made-up panels, run in node.

The stand-ins behave as Plasma 6.7 did in a hidden session: a bar's widgets() lists them as they were made,
the order on screen is its AppletOrder setting, and a tray's settings sit on the tray widget itself.

    python3 -I scripts/test-layout.py
"""
import json
import re
import shutil
import subprocess
import unittest
from pathlib import Path

LAYOUT = Path(__file__).resolve().parent.parent / "system" / "nizho-layout.js"
NODE = shutil.which("node")
STYLE = LAYOUT.parent.parent / "desktop" / "plasma-style" / "panel"
DESKTOP = LAYOUT.parent.parent / "desktop"

# The bar an account has today: widgets in the order the script made them.
TODAY = ["org.nizho.launcher", "org.nizho.brand", "org.kde.plasma.panelspacer", "org.nizho.search",
         "org.nizho.statuspill", "org.nizho.quicksettings", "org.nizho.spaces", "org.kde.plasma.systemtray",
         "org.kde.plasma.digitalclock"]
ENTRIES = ["org.kde.kscreen", "org.kde.plasma.battery", "org.kde.plasma.bluetooth", "org.kde.plasma.brightness",
           "org.kde.plasma.clipboard", "org.kde.plasma.devicenotifier", "org.kde.plasma.keyboardindicator",
           "org.kde.plasma.keyboardlayout", "org.kde.plasma.manage-inputmethod",
           "org.kde.plasma.mediacontroller", "org.kde.plasma.networkmanagement",
           "org.kde.plasma.notifications", "org.kde.plasma.printmanager", "org.kde.plasma.volume"]
NOTE = "org.kde.plasma.notifications"
CLIP = "org.kde.plasma.clipboard"
OFF = [NOTE, CLIP]  # kept loaded, icon switched off
KEPT = [CLIP, NOTE]

HARNESS = r"""
const vm = require('vm');
const fs = require('fs');
const source = fs.readFileSync(process.argv[1], 'utf8');
const input = JSON.parse(process.argv[2]);
let nextId = 1;
const LEFT_OUT = '/usr/share/plasma/plasmoids/org.nizho.quicksettings/contents/left-out';

function configured(o, config) {
    o.config = config || {};
    o.currentConfigGroup = [];
    // A wallpaper's settings are kept apart, by plugin, as Plasma keeps them.
    o.walls = {};
    const box = () => o.currentConfigGroup[0] === 'Wallpaper' ? (o.walls[o.currentConfigGroup[1]] ||= {}) : o.config;
    o.readConfig = (k, d) => k in box() ? box()[k] : d;
    o.writeConfig = (k, v) => { box()[k] = Array.isArray(v) ? v.slice() : v; };
    Object.defineProperty(o, 'configKeys', { get: () => Object.keys(box()) });
    o.reloadConfig = () => {};
    return o;
}
let panels = [];
function makePanel(screen) {
    const p = configured({ id: nextId++, screen, location: 'top', height: 36, list: [] });
    p.widgets = () => p.list.slice();
    p.addWidget = (type, config) => {
        const w = configured({ id: nextId++, type, index: -1 }, config);
        w.remove = () => { p.list = p.list.filter(x => x !== w); };
        p.list.push(w);
        // Plasma appends it to the saved order.
        p.config.AppletOrder = (p.config.AppletOrder ? p.config.AppletOrder + ';' : '') + w.id;
        return w;
    };
    p.remove = () => { panels = panels.filter(x => x !== p); };
    panels.push(p);
    return p;
}
const desks = [];
function makeDesk(screen, config) {
    const d = configured({ screen, list: (input.onDesktop || []).map(type => ({ type })), wallpaperPlugin: 'org.kde.image' }, config);
    d.widgets = type => d.list.filter(w => !type || w.type === type);
    d.addWidget = (type, ...place) => { const w = configured({ id: nextId++, type, place }); d.list.push(w); return w; };
    return d;
}
// A screen with no bar yet, like one just plugged in, has no marks either.
for (let s = 0; s < input.screens; s++)
    desks.push(makeDesk(s, input.bars.some(b => b.screen === s) ? Object.assign({}, input.marks) : {}));
for (const bar of input.bars) {
    const p = makePanel(bar.screen);
    for (const type of bar.widgets)
        p.addWidget(type, type === 'org.kde.plasma.systemtray' ? JSON.parse(JSON.stringify(bar.tray)) : {});
}

(input.walls || []).forEach((w, s) => {
    if (w) { desks[s].wallpaperPlugin = w[0]; desks[s].walls[w[0]] = Object.assign({}, w[1]); }
});

// before: what the caller puts in front of the script ("" for the global theme, which runs it as it is).
function run(before) {
    const context = vm.createContext({
        screenCount: input.screens,
        desktops: () => desks,
        desktopById: () => null,
        panels: () => panels.slice(),
        Panel: function () { return makePanel(0); },
        languageId: input.language || 'en',
        language: 'not a code',
        fileExists: path => (input.files || []).includes(path),
    });
    vm.runInContext(before + source, context);
}
function state() {
    return panels.map(p => {
        const saved = String(p.config.AppletOrder || '').split(';');
        const row = p.list.slice().sort((a, b) => saved.indexOf(String(a.id)) - saved.indexOf(String(b.id)));
        const tray = p.list.filter(w => w.type === 'org.kde.plasma.systemtray')[0];
        return { screen: p.screen, order: row.map(w => w.type), tray: tray ? tray.config : null };
    });
}

const out = [];
for (const step of input.steps) {
    if (step === 'first') run('');
    else if (step === 'login') run('var nizhoKeepPanels = true; ');
    else if (step === 'back') run('var nizhoKeepPanels = true; var nizhoBringBack = true; ');
    else if (step === 'delete bar') panels = panels.slice(1);
    else if (step === 'firstrun') run('var nizhoReshape = true; ');
    else if (step === 'remove menu')
        panels.forEach(p => p.list.filter(w => w.type === 'org.nizho.quicksettings').forEach(w => w.remove()));
    else if (step === 'add menu') panels.forEach(p => p.addWidget('org.nizho.quicksettings', {}));
    else if (step === 'version without menu') input.files = [...(input.files || []), LEFT_OUT];
    else if (step === 'version with menu') input.files = input.files.filter(f => f !== LEFT_OUT);
    else if (step === 'add network') {
        panels.forEach(p => p.list.filter(w => w.type === 'org.kde.plasma.systemtray')
            .forEach(w => w.config.extraItems.push('org.kde.plasma.networkmanagement')));
    }
    // A copy: the settings of a tray are one object that the next step changes.
    out.push(JSON.parse(JSON.stringify(input.askWalls ? desks.map(d => [d.wallpaperPlugin, d.walls[d.wallpaperPlugin] || {}]) : input.askDesktop ? desks.map(d => ({ widgets: d.list.map(w => [w.type, w.place || null]), config: d.config })) : state())));
}
console.log(JSON.stringify(out));
"""

# Every earlier step of the script is already done on an account that has today's bar.
MARKS = {"nizhoTopBar": "added", **{f"nizhoBarV{n}": "done" for n in range(2, 7)}}


def today_tray(**more):
    return {"extraItems": ENTRIES + ["org.example.added"],
            "knownItems": ENTRIES + ["org.kde.kdeconnect"],
            "hiddenItems": ["org.kde.plasma.volume", "org.kde.plasma.networkmanagement",
                            "org.kde.plasma.brightness", "org.kde.plasma.bluetooth", "plasmashell_microphone"],
            **more}


def bar(screen=0, widgets=None, tray=None):
    return {"screen": screen, "widgets": widgets or TODAY, "tray": tray or today_tray()}


def run(steps, bars=(), screens=1, marks=None, **more):
    data = {"steps": steps, "bars": list(bars), "screens": screens, "marks": MARKS if marks is None else marks, **more}
    out = subprocess.run([NODE, "-e", HARNESS, str(LAYOUT), json.dumps(data)], capture_output=True, text=True)
    if out.returncode:
        raise AssertionError(out.stderr)
    return json.loads(out.stdout)


def short(order):
    return [t.rsplit(".", 1)[1] for t in order]


@unittest.skipUnless(NODE, "needs node")
class Layout(unittest.TestCase):
    def test_no_spaces_switcher_while_the_ribbon_shows_the_desktops(self):
        spaces, mark = "org.nizho.spaces", "~/.config/nizho/dock-spaces-done"
        for step, marks in (("first", {}), ("firstrun", {}), ("login", {})):       # a new account, a reshaped one, a new screen
            state = run([step, "login"], marks=marks, screens=2, files=[mark])
            self.assertEqual([spaces in p["order"] for p in state[1]], [False, False], step)
            state = run([step, "login"], marks=marks, screens=2)
            self.assertEqual([spaces in p["order"] for p in state[1]], [True, True], step)
        old = bar(widgets=[t for t in TODAY if t != spaces])                       # a bar from before the switcher
        self.assertNotIn(spaces, run(["login"], [old], marks={}, files=[mark])[0][0]["order"])
        self.assertIn(spaces, run(["login"], [old], marks={})[0][0]["order"])

    def test_a_new_account(self):
        state = run(["first", "login", "login"], marks={})
        [panel] = state[0]
        self.assertEqual(short(panel["order"])[-3:], ["systemtray", "quicksettings", "digitalclock"])
        tray = panel["tray"]
        self.assertEqual(sorted(tray["extraItems"]), sorted(KEPT))
        self.assertEqual(tray["disabledStatusNotifiers"], OFF)
        for entry in ENTRIES:
            self.assertIn(entry, tray["knownItems"], "Plasma would add it back")
        self.assertEqual(state[1], state[0])
        self.assertEqual(state[2], state[0])

    CLOCK = "org.nizho.widget.clock"
    CLOCK_FILE = "/usr/share/plasma/plasmoids/org.nizho.widget.clock/metadata.json"

    def desktops(self, steps, **more):
        return run(steps, askDesktop=True, files=more.pop("files", [self.CLOCK_FILE]), **more)

    def test_a_new_account_gets_one_clock_on_its_first_screen(self):
        for state in self.desktops(["first", "login", "login"], screens=2, marks={}):
            first, second = state
            self.assertEqual(first["widgets"], [[self.CLOCK, [16, 16, 160, 160]]])
            self.assertEqual((first["config"]["alignment"], first["config"]["arrangement"]), (1, 1))
            # Unsorted: Plasma moves sorted files along for a new one, also under a widget.
            self.assertEqual(first["config"]["sortMode"], -1)
            self.assertEqual(second["widgets"], [])
            self.assertNotIn("alignment", second["config"])

    def test_files_stay_clear_of_the_clock_in_a_language_written_from_the_right(self):
        for language, side in (("ar", 0), ("ur", 0), ("he", 0), ("ckb", 0), ("ta", 1), ("arn", 1), ("en", 1)):
            [desk] = self.desktops(["first"], marks={}, language=language)[0]
            self.assertEqual(desk["config"]["alignment"], side, language)

    def test_an_account_that_has_a_desktop_gets_no_clock(self):
        # Every later sign-in, and firstrun reshaping a desktop made before Nizho.
        for steps, bars in ((["login"], [bar()]), (["login"], []), (["firstrun", "login"], [])):
            for state in self.desktops(steps, bars=bars):
                self.assertEqual(state[0]["widgets"], [], steps)
                self.assertNotIn("alignment", state[0]["config"])
                self.assertNotIn("sortMode", state[0]["config"])
        firstrun = (LAYOUT.parent / "nizho-plasma-firstrun").read_text()
        self.assertIn('string:"var nizhoReshape = true; $(cat "$LAYOUT")"', firstrun)

    def test_no_clock_twice_and_none_without_the_widget(self):
        self.assertEqual(self.desktops(["first"], marks={}, onDesktop=[self.CLOCK])[0][0]["widgets"], [[self.CLOCK, None]])
        self.assertEqual(self.desktops(["first"], marks={}, files=[])[0][0]["widgets"], [])

    def test_todays_bar(self):
        state = run(["login", "login"], [bar()])
        [panel] = state[0]
        self.assertEqual(short(panel["order"]), ["launcher", "brand", "panelspacer", "search", "statuspill",
                                                 "spaces", "systemtray", "quicksettings", "digitalclock"])
        tray = panel["tray"]
        self.assertEqual(tray["extraItems"], KEPT + ["org.example.added"])
        self.assertEqual(tray["disabledStatusNotifiers"], OFF)
        self.assertEqual(tray["hiddenItems"], ["plasmashell_microphone"])
        for entry in ENTRIES:
            self.assertIn(entry, tray["knownItems"])
        self.assertEqual(state[1], state[0], "a second run changes nothing")

    def test_what_a_person_changed_stays(self):
        moved = [t for t in TODAY if t != "org.nizho.quicksettings"]
        moved.insert(2, "org.nizho.quicksettings")
        tray = today_tray(shownItems=["org.kde.plasma.volume"], disabledStatusNotifiers=["org.example.quiet"])
        [panel] = run(["login"], [bar(widgets=moved, tray=tray)])[0]
        self.assertEqual(panel["order"], moved, "a button that was moved stays where it was put")
        self.assertIn("org.kde.plasma.volume", panel["tray"]["extraItems"])
        self.assertIn("org.kde.plasma.volume", panel["tray"]["hiddenItems"])
        self.assertEqual(panel["tray"]["disabledStatusNotifiers"], ["org.example.quiet"] + OFF)

    def test_the_button_added_back_takes_its_entries_out_again(self):
        state = run(["login", "remove menu", "login", "login", "add menu", "login", "login"], [bar()])
        [panel] = state[5]
        self.assertEqual(panel["tray"]["extraItems"], KEPT + ["org.example.added"])
        self.assertEqual(panel["tray"]["disabledStatusNotifiers"], OFF)
        self.assertEqual(state[6], state[5])

    def test_a_tray_entry_added_back_stays(self):
        state = run(["login", "add network", "login"], [bar()])
        self.assertIn("org.kde.plasma.networkmanagement", state[2][0]["tray"]["extraItems"])
        self.assertEqual(state[2], state[1])

    def test_without_our_button_nothing_changes(self):
        widgets = [t for t in TODAY if t != "org.nizho.quicksettings"]
        [panel] = run(["login"], [bar(widgets=widgets)])[0]
        self.assertEqual(panel["order"], widgets)
        self.assertEqual(panel["tray"], today_tray())

    def test_notifications_removed_by_the_person_are_not_touched(self):
        tray = today_tray(extraItems=[e for e in ENTRIES if e != NOTE])
        [panel] = run(["login"], [bar(tray=tray)])[0]
        self.assertNotIn(NOTE, panel["tray"]["extraItems"])
        self.assertEqual(panel["tray"]["disabledStatusNotifiers"], [CLIP])

    def test_two_screens(self):
        state = run(["login", "login"], [bar(0), bar(1)], screens=2)
        for panel in state[0]:
            self.assertEqual(panel["tray"]["extraItems"], KEPT + ["org.example.added"])
            self.assertEqual(short(panel["order"])[-2:], ["quicksettings", "digitalclock"])
        self.assertEqual(state[1], state[0])

    def test_a_deleted_bar_comes_back_only_when_asked_for(self):
        fresh = run(["first"], screens=2, marks={})[0]
        state = run(["first", "delete bar", "login", "back", "back", "login"], screens=2, marks={})
        self.assertEqual([p["screen"] for p in state[2]], [1], "signing in does not bring it back")
        self.assertEqual(sorted(p["screen"] for p in state[3]), [0, 1])
        back = [p for p in state[3] if p["screen"] == 0]
        self.assertEqual([back[0]["order"], back[0]["tray"]["extraItems"], back[0]["tray"]["disabledStatusNotifiers"]],
                         [fresh[0]["order"], fresh[0]["tray"]["extraItems"], fresh[0]["tray"]["disabledStatusNotifiers"]], "as on a new account")
        self.assertEqual(state[4], state[3], "asked twice: one bar")
        self.assertEqual(state[5], state[3])

    def test_the_last_bar_comes_back_after_a_sign_in_without_one(self):
        state = run(["first", "delete bar", "login", "back"], marks={})
        self.assertEqual(state[2], [])
        self.assertEqual(state[3][0]["order"], state[0][0]["order"])
        self.assertEqual(state[3][0]["tray"]["extraItems"], state[0][0]["tray"]["extraItems"])

    def test_the_tray_gets_back_what_was_taken_with_no_button_anywhere(self):
        state = run(["login", "remove menu", "login", "login"], [bar()])
        [panel] = state[2]
        self.assertEqual(panel["tray"]["disabledStatusNotifiers"], [])
        for entry in ENTRIES + ["org.example.added"]:
            self.assertIn(entry, panel["tray"]["extraItems"])
        self.assertEqual(len(panel["tray"]["extraItems"]), len(ENTRIES) + 1)
        self.assertEqual(state[3], state[2])

    def test_a_new_account_gets_them_too(self):
        state = run(["first", "remove menu", "login"], marks={})
        [panel] = state[2]
        for entry in ENTRIES:
            self.assertIn(entry, panel["tray"]["extraItems"])
        self.assertEqual(panel["tray"]["disabledStatusNotifiers"], [])

    def test_a_bar_made_for_a_new_screen_gives_back_too(self):
        state = run(["login", "remove menu", "login"], [bar()], screens=2)
        self.assertEqual(len(state[0]), 2)
        for panel in state[2]:
            for entry in ENTRIES:
                self.assertIn(entry, panel["tray"]["extraItems"])

    def test_one_button_left_on_another_screen_is_enough(self):
        without = [t for t in TODAY if t != "org.nizho.quicksettings"]
        state = run(["login", "login"], [bar(0, without), bar(1)], screens=2)
        second = [p for p in state[1] if p["screen"] == 1][0]
        self.assertEqual(second["tray"]["disabledStatusNotifiers"], OFF)

    def test_a_version_without_the_menu_shows_kdes_icons_until_it_is_back(self):
        state = run(["login", "version without menu", "login", "login", "version with menu", "login"], [bar()])
        [panel] = state[2]
        self.assertEqual(sorted(panel["tray"]["extraItems"]), sorted(ENTRIES + ["org.example.added"]))
        self.assertEqual(panel["tray"]["disabledStatusNotifiers"], [])
        self.assertIn("org.nizho.quicksettings", panel["order"], "the empty stand-in keeps the button's place")
        self.assertEqual(state[3], state[2])
        [panel] = state[5]
        self.assertEqual(panel["tray"]["extraItems"], KEPT + ["org.example.added"])
        self.assertEqual(panel["tray"]["disabledStatusNotifiers"], OFF)
        self.assertEqual(panel["order"], state[0][0]["order"])

    def test_a_new_account_on_a_version_without_the_menu(self):
        state = run(["version without menu", "first", "login", "version with menu", "login"], marks={})
        for step in (1, 2):
            self.assertEqual(sorted(state[step][0]["tray"]["extraItems"]), sorted(ENTRIES), "at once, not at the next sign-in")
            self.assertEqual(state[step][0]["tray"]["disabledStatusNotifiers"], [])
        self.assertEqual(sorted(state[4][0]["tray"]["extraItems"]), sorted(KEPT))

    def test_a_new_account_gets_no_empty_clock(self):
        left_out = self.CLOCK_FILE.replace("metadata.json", "contents/left-out")
        self.assertEqual(self.desktops(["first"], marks={}, files=[self.CLOCK_FILE, left_out])[0][0]["widgets"], [])

    def test_a_persons_own_switched_off_notifications_stay_off(self):
        widgets = [t for t in TODAY if t != "org.nizho.quicksettings"]
        tray = today_tray(disabledStatusNotifiers=[NOTE])
        [panel] = run(["login"], [bar(widgets=widgets, tray=tray)])[0]
        self.assertEqual(panel["tray"]["disabledStatusNotifiers"], [NOTE])


class AScreenSeenForTheFirstTime(unittest.TestCase):
    """It comes with Plasma's plain picture (no picture of its own saved) and takes the main screen's wallpaper."""

    RIBBON = ["com.github.zzag.dynamic", {"Image": "file:///r.avif", "NizhoDefault": "file:///r.avif", "FillMode": 2,
                                          "ManualLatitude": 12.5, "ManualLongitude": 80.25}]
    OWN = ["org.kde.image", {"Image": "file:///home/u/own.png"}]
    NEW = ["org.kde.image", {}]

    def walls(self, *walls, step="login"):
        out = run([step], [bar()] if step == "login" else [], screens=len(walls), walls=list(walls), askWalls=True)
        return out[0]

    def test_it_takes_the_main_screens(self):
        self.assertEqual(self.walls(self.RIBBON, self.NEW, self.NEW), [self.RIBBON] * 3)

    def test_a_picture_the_person_chose_for_a_screen_stays(self):
        self.assertEqual(self.walls(self.RIBBON, self.OWN), [self.RIBBON, self.OWN])
        self.assertEqual(self.walls(self.RIBBON, ["org.kde.color", {}]), [self.RIBBON, ["org.kde.color", {}]])

    def test_the_main_screens_own_picture_goes_along_too(self):
        self.assertEqual(self.walls(self.OWN, self.NEW), [self.OWN, self.OWN])

    def test_a_new_screen_that_became_the_main_one_takes_the_others(self):
        self.assertEqual(self.walls(self.NEW, self.OWN), [self.OWN, self.OWN])

    def test_nothing_to_take_from_changes_nothing(self):
        self.assertEqual(self.walls(self.NEW, self.NEW), [self.NEW, self.NEW])


class TheMiddleOfTheBar(unittest.TestCase):
    """A 36px bar leaves a widget 22px. The search circle, the pill and the menu button keep 28px, so they stand
    past their widget and must stand as far above it as below. Read from the source: a plasmoid's main.qml does
    not load outside plasmashell. Measured in a hidden session on 27 December: all three at 4 to 32 of 36."""
    PART = 28

    def part(self, widget, opening):
        """The one line that draws the part, from its opening words."""
        lines = [line for line in (DESKTOP / widget / "contents/ui/main.qml").read_text().splitlines() if opening in line]
        self.assertEqual(len(lines), 1, f"{widget}: {opening}")
        return lines[0]

    def test_the_parts_fit_the_bar_on_whole_pixels(self):
        asked = int(re.search(r"^var BAR_HEIGHT = (\d+);", LAYOUT.read_text(), re.M)[1])
        self.assertGreaterEqual(asked, self.PART)
        self.assertEqual((asked - self.PART) % 2, 0, "half a pixel above and below")

    def test_the_search_circle_is_in_the_middle(self):
        circle = self.part("plasma-search", "width: Math.max(28, Math.min(parent.width, parent.height) - 4)")
        self.assertIn("anchors.centerIn: parent;", circle)
        self.assertIn("height: width;", circle)
        # What can be pressed is in the middle too, and no lower than the circle.
        press = self.part("plasma-search", "MouseArea { id: ma;")
        self.assertIn("anchors.centerIn: parent;", press)
        self.assertIn("height: Math.max(parent.height, circle.height);", press)

    def test_the_pill_is_in_the_middle(self):
        source = (DESKTOP / "plasma-statuspill/contents/ui/main.qml").read_text()
        capsule = source[source.index("id: capsule"):]
        self.assertRegex(capsule[:400], r"\n\s+y: Math\.round\(\(pill\.height - height\) / 2\)\n")
        drawn = self.part("plasma-statuspill", "height: Math.min(Math.max(28, parent.height - 4), Kirigami.Units.gridUnit * 1.9)")
        self.assertIn("anchors.centerIn: parent;", drawn)
        # The capture dots stand beside the pill, not beside the widget.
        self.assertIn("y: capsule.y;", self.part("plasma-statuspill", "x: capsule.width;"))

    def test_the_menu_button_is_in_the_middle(self):
        source = (DESKTOP / "plasma-quicksettings/contents/ui/main.qml").read_text()
        button = source[source.index("        BarButton {"):]
        button = button[:button.index("ink:")]
        self.assertIn("anchors.centerIn: parent\n", button)
        self.assertIn("height: Math.max(28, Math.min(parent.height - 4, implicitHeight))\n", button)


class TheBarsHeight(unittest.TestCase):
    """Plasma never draws a panel lower than its frame's top and bottom corner pieces together. With 24px
    corners the bar was 48px high although the layout asked for 36 (VM, 26 December)."""

    def test_the_panel_style_leaves_room_for_the_height_asked_for(self):
        asked = int(re.search(r"^var BAR_HEIGHT = (\d+);", LAYOUT.read_text(), re.M)[1])
        files = sorted(STYLE.rglob("panel-background.svg"))
        self.assertEqual(len(files), 2)
        for file in files:
            svg = file.read_text()
            for side in ("left", "right"):
                corners = [int(re.search(rf'<g id="{edge}{side}"[^>]*><rect width="\d+" height="(\d+)"', svg)[1])
                           for edge in ("top", "bottom")]
                self.assertLessEqual(sum(corners), asked, f"{file.relative_to(STYLE)}, {side} corners")


if __name__ == "__main__":
    unittest.main()
