#!/usr/bin/env python3
"""Tests system/nizho-layout.js's way back from the top bar menu of a newer image, on made-up panels in node.

The panel starts as the newer image's script saves it. That script is not in this repository yet; with
NIZHO_MENU_LAYOUT=<path to it> the round trip also runs it: its update, this script, its update again.

    python3 -I scripts/test-menuback.py
"""
import json
import os
import shutil
import subprocess
import unittest
from pathlib import Path

LAYOUT = Path(__file__).resolve().parent.parent / "system" / "nizho-layout.js"
NODE = shutil.which("node")
MENU_LAYOUT = os.environ.get("NIZHO_MENU_LAYOUT")

NOTE, CLIP = "org.kde.plasma.notifications", "org.kde.plasma.clipboard"
TAKEN = ["org.kde.kscreen", "org.kde.plasma.battery", "org.kde.plasma.bluetooth", "org.kde.plasma.brightness",
         "org.kde.plasma.devicenotifier", "org.kde.plasma.keyboardindicator", "org.kde.plasma.keyboardlayout",
         "org.kde.plasma.manage-inputmethod", "org.kde.plasma.mediacontroller", "org.kde.plasma.networkmanagement",
         "org.kde.plasma.printmanager", "org.kde.plasma.volume"]
COVERED = ["org.kde.plasma.volume", "org.kde.plasma.networkmanagement", "org.kde.plasma.brightness",
           "org.kde.plasma.bluetooth"]  # this image's quick settings covers these: their icons stay hidden
MARKS = {"nizhoTopBar": "added", **{f"nizhoBarV{n}": "done" for n in range(2, 7)}}
BAR = ["org.nizho.launcher", "org.nizho.brand", "org.kde.plasma.panelspacer", "org.nizho.search",
       "org.nizho.statuspill", "org.nizho.spaces", "org.kde.plasma.systemtray", "org.nizho.quicksettings",
       "org.kde.plasma.digitalclock"]

HARNESS = r"""
const vm = require('vm');
const fs = require('fs');
const input = JSON.parse(process.argv[1]);
let nextId = 1;
function configured(o, config) {
    o.config = config;
    o.currentConfigGroup = [];
    o.readConfig = (k, d) => k in o.config ? o.config[k] : d;
    o.writeConfig = (k, v) => { o.config[k] = Array.isArray(v) ? v.slice() : v; };
    return o;
}
const desk = configured({ screen: 0 }, input.marks);
const panel = configured({ id: nextId++, screen: 0, location: 'top', height: 36, list: [] }, {});
panel.widgets = () => panel.list.slice();
for (const type of input.widgets)
    panel.list.push(configured({ id: nextId++, type, index: -1 },
        type === 'org.kde.plasma.systemtray' ? input.tray : {}));
panel.config.AppletOrder = panel.list.map(w => w.id).join(';');
const tray = panel.list.filter(w => w.type === 'org.kde.plasma.systemtray')[0];

const out = [];
for (const script of input.scripts) {
    const context = vm.createContext({ screenCount: 1, desktops: () => [desk], desktopById: () => null,
        panels: () => [panel], Panel: function () { throw new Error('no new bar expected'); } });
    vm.runInContext('var nizhoKeepPanels = true;\n' + fs.readFileSync(script, 'utf8'), context);
    out.push(JSON.parse(JSON.stringify({ tray: tray.config, marks: desk.config })));
}
console.log(JSON.stringify(out));
"""


def run(scripts, tray, marks):
    data = {"scripts": [str(s) for s in scripts], "tray": tray, "marks": marks, "widgets": BAR}
    out = subprocess.run([NODE, "-e", HARNESS, json.dumps(data)], capture_output=True, text=True)
    if out.returncode:
        raise AssertionError(out.stderr)
    return json.loads(out.stdout)


def as_the_menu_left_it():
    return {"extraItems": [CLIP, NOTE, "org.example.added"], "knownItems": TAKEN + [CLIP, NOTE],
            "hiddenItems": ["plasmashell_microphone"], "disabledStatusNotifiers": ["org.example.quiet", NOTE, CLIP],
            "nizhoMenuTook": TAKEN, "nizhoMenuHid": [NOTE, CLIP]}


@unittest.skipUnless(NODE, "needs node")
class GoingBack(unittest.TestCase):
    def test_the_tray_gets_back_what_the_menu_took(self):
        first, second = run([LAYOUT, LAYOUT], as_the_menu_left_it(), {**MARKS, "nizhoBarV7": "done"})
        tray = first["tray"]
        self.assertEqual(sorted(tray["extraItems"]), sorted(TAKEN + [CLIP, NOTE, "org.example.added"]))
        self.assertEqual(sorted(tray["hiddenItems"]), sorted(COVERED + ["plasmashell_microphone"]))
        self.assertEqual(tray["disabledStatusNotifiers"], ["org.example.quiet"], "a person's own stays off")
        self.assertEqual((tray["nizhoMenuTook"], tray["nizhoMenuHid"]), ([], []))
        self.assertEqual(first["marks"]["nizhoBarV7"], "", "an update to the menu takes them out again")
        self.assertEqual(second, first, "a second run changes nothing")

    def test_a_tray_the_menu_never_touched_is_left_alone(self):
        tray = {"extraItems": ["org.kde.plasma.battery"], "hiddenItems": [], "disabledStatusNotifiers": [NOTE]}
        [state] = run([LAYOUT], dict(tray), dict(MARKS))
        self.assertEqual(state["tray"], tray)
        self.assertNotIn("nizhoBarV7", state["marks"])

    @unittest.skipUnless(MENU_LAYOUT, "set NIZHO_MENU_LAYOUT to the menu's layout script")
    def test_menu_then_back_then_menu_again(self):
        before = {"extraItems": TAKEN + [CLIP, NOTE], "knownItems": TAKEN + [CLIP, NOTE],
                  "hiddenItems": COVERED + ["plasmashell_microphone"]}
        menu, back, again = run([MENU_LAYOUT, LAYOUT, MENU_LAYOUT], before, dict(MARKS))
        self.assertEqual(sorted(menu["tray"]["extraItems"]), [CLIP, NOTE])
        self.assertEqual(sorted(back["tray"]["extraItems"]), sorted(TAKEN + [CLIP, NOTE]))
        self.assertEqual(sorted(back["tray"]["hiddenItems"]), sorted(COVERED + ["plasmashell_microphone"]))
        self.assertEqual(back["tray"]["disabledStatusNotifiers"], [])
        self.assertEqual(again, menu)


if __name__ == "__main__":
    unittest.main()
