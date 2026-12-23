#!/usr/bin/env python3
"""Tests system/nizho-layout.js's step for the top bar menu against made-up panels, run in node.

The stand-ins behave as Plasma 6.7 did in a hidden session: a bar's widgets() lists them as they were made,
the order on screen is its AppletOrder setting, and a tray's settings sit on the tray widget itself.

    python3 -I scripts/test-layout.py
"""
import json
import shutil
import subprocess
import unittest
from pathlib import Path

LAYOUT = Path(__file__).resolve().parent.parent / "system" / "nizho-layout.js"
NODE = shutil.which("node")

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

function configured(o, config) {
    o.config = config || {};
    o.currentConfigGroup = [];
    o.readConfig = (k, d) => k in o.config ? o.config[k] : d;
    o.writeConfig = (k, v) => { o.config[k] = Array.isArray(v) ? v.slice() : v; };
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
// A screen with no bar yet, like one just plugged in, has no marks either.
for (let s = 0; s < input.screens; s++)
    desks.push(configured({ screen: s }, input.bars.some(b => b.screen === s) ? Object.assign({}, input.marks) : {}));
for (const bar of input.bars) {
    const p = makePanel(bar.screen);
    for (const type of bar.widgets)
        p.addWidget(type, type === 'org.kde.plasma.systemtray' ? JSON.parse(JSON.stringify(bar.tray)) : {});
}

function run(keep) {
    const context = vm.createContext({
        screenCount: input.screens,
        desktops: () => desks,
        desktopById: () => null,
        panels: () => panels.slice(),
        Panel: function () { return makePanel(0); },
    });
    vm.runInContext((keep ? 'var nizhoKeepPanels = true;\n' : '') + source, context);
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
    if (step === 'first') run(false);
    else if (step === 'login') run(true);
    else if (step === 'remove menu')
        panels.forEach(p => p.list.filter(w => w.type === 'org.nizho.quicksettings').forEach(w => w.remove()));
    else if (step === 'add menu') panels.forEach(p => p.addWidget('org.nizho.quicksettings', {}));
    else if (step === 'add network') {
        panels.forEach(p => p.list.filter(w => w.type === 'org.kde.plasma.systemtray')
            .forEach(w => w.config.extraItems.push('org.kde.plasma.networkmanagement')));
    }
    out.push(state());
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


def run(steps, bars=(), screens=1, marks=None):
    data = {"steps": steps, "bars": list(bars), "screens": screens, "marks": MARKS if marks is None else marks}
    out = subprocess.run([NODE, "-e", HARNESS, str(LAYOUT), json.dumps(data)], capture_output=True, text=True)
    if out.returncode:
        raise AssertionError(out.stderr)
    return json.loads(out.stdout)


def short(order):
    return [t.rsplit(".", 1)[1] for t in order]


@unittest.skipUnless(NODE, "needs node")
class Layout(unittest.TestCase):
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

    def test_a_persons_own_switched_off_notifications_stay_off(self):
        widgets = [t for t in TODAY if t != "org.nizho.quicksettings"]
        tray = today_tray(disabledStatusNotifiers=[NOTE])
        [panel] = run(["login"], [bar(widgets=widgets, tray=tray)])[0]
        self.assertEqual(panel["tray"]["disabledStatusNotifiers"], [NOTE])


if __name__ == "__main__":
    unittest.main()
