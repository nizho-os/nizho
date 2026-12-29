#!/usr/bin/env python3
"""The desktop's first picture must already be the right one, offline.

    python3 -I scripts/test-first-wallpaper.py

Seen on a Nokia on 23 December: a new account's desktop showed the global theme's plain picture and
changed to the time of day's picture about six seconds later. So the layout Plasma runs before it
shows a new desktop has to choose the wallpaper itself, with the place nizho-wallpaper prepare wrote.
Runs system/nizho-layout.js in node against made-up desktops (skipped without node), and checks that
the image installs the step that runs before Plasma and no later one.
"""
import json
import re
import shutil
import subprocess
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
LAYOUT = ROOT / "system" / "nizho-layout.js"
NODE = shutil.which("node")
AVIF = "/usr/share/wallpapers/Nizho-Ribbon/contents/images/dynamic.avif"
META = "/usr/share/plasma/wallpapers/com.github.zzag.dynamic/metadata.json"
RIBBON = "com.github.zzag.dynamic"
EMERALD = "file://" + AVIF + "#emerald"

HARNESS = r"""
const vm = require('vm'), fs = require('fs');
const input = JSON.parse(process.argv[2]);
// Settings per group, as Plasma keeps them.
function configured(o, config) {
    o.config = config || {};
    o.currentConfigGroup = [];
    const g = () => o.config[[].concat(o.currentConfigGroup).join('/')] || (o.config[[].concat(o.currentConfigGroup).join('/')] = {});
    o.readConfig = (k, d) => k in g() ? g()[k] : d;
    o.writeConfig = (k, v) => { g()[k] = v; };
    return o;
}
const desks = input.desks.map((d, i) => configured({ screen: i, wallpaperPlugin: d.plugin }, d.config));
let panels = [], id = 1;
function Panel() {
    const p = configured({ id: id++, list: [] });
    p.widgets = () => p.list.slice();
    p.addWidget = type => { const w = configured({ id: id++, type }); w.remove = () => {}; p.list.push(w); return w; };
    panels.push(p);
    return p;
}
const context = { screenCount: desks.length, desktops: () => desks, desktopById: () => null, panels: () => panels, Panel,
    fileExists: f => input.files.includes(f),
    ConfigFile: (file, group) => ({ readEntry: k => file !== 'nizhowallpaperrc' ? '' : (group === 'Location' ? input.place[k] : group === 'Default' && k === 'Image' ? input.image : '') || '' }) };
if (input.keep) context.nizhoKeepPanels = true;
vm.runInContext(fs.readFileSync(process.argv[1], 'utf8'), vm.createContext(context));
console.log(JSON.stringify(desks.map(d => ({ plugin: d.wallpaperPlugin, set: d.config['Wallpaper/com.github.zzag.dynamic/General'] || null }))));
"""


@unittest.skipUnless(NODE, "node not installed")
class NewDesktop(unittest.TestCase):
    def layout(self, desks=None, place=None, files=(AVIF, META), keep=False, image="file://" + AVIF):
        data = {"image": image, "desks": desks or [{"plugin": "org.kde.image"}], "files": list(files), "keep": keep,
                "place": {"Latitude": "-33.87", "Longitude": "151.21"} if place is None else place}
        out = subprocess.run([NODE, "-e", HARNESS, str(LAYOUT), json.dumps(data)],
                             capture_output=True, text=True, timeout=30)
        self.assertEqual(out.returncode, 0, out.stderr)
        return json.loads(out.stdout)

    def test_starts_on_the_ribbon_at_the_known_place(self):
        want = {"plugin": RIBBON, "set": {"Image": "file://" + AVIF, "NizhoDefault": "file://" + AVIF, "FillMode": 2, "AutoDetectLocation": False,
                                          "ManualLatitude": -33.87, "ManualLongitude": 151.21}}
        self.assertEqual(self.layout([{"plugin": "org.kde.image"}] * 2), [want, want])

    def test_dark_starts_on_emerald_waves(self):
        got = self.layout(image=EMERALD)[0]
        self.assertEqual((got["plugin"], got["set"]["Image"], got["set"]["NizhoDefault"]), (RIBBON, EMERALD, EMERALD))
        for odd in ("", "file:///home/u/x.png"):     # prepare did not get there, or a damaged file
            self.assertEqual(self.layout(image=odd)[0]["set"]["Image"], "file://" + AVIF)

    def test_without_a_place_it_writes_no_coordinates(self):
        for place in ({}, {"Latitude": "x", "Longitude": "1.00"}, {"Latitude": "1.00"}):
            got = self.layout(place=place)[0]
            self.assertEqual(got["plugin"], RIBBON)
            self.assertNotIn("ManualLatitude", got["set"])

    def test_a_desktop_with_a_picture_of_its_own_keeps_it(self):
        own = {"Wallpaper/org.kde.image/General": {"Image": "file:///home/u/mine.png"}}
        self.assertEqual(self.layout([{"plugin": "org.kde.image", "config": own}])[0], {"plugin": "org.kde.image", "set": None})
        self.assertEqual(self.layout([{"plugin": "org.kde.color"}])[0], {"plugin": "org.kde.color", "set": None})

    def test_without_the_plugin_or_the_picture_the_theme_picture_stays(self):
        for files in ((AVIF,), (META,), ()):
            self.assertEqual(self.layout(files=files)[0]["plugin"], "org.kde.image")

    def test_the_run_at_every_sign_in_touches_no_wallpaper(self):
        self.assertEqual(self.layout(keep=True)[0], {"plugin": "org.kde.image", "set": None})


class Wiring(unittest.TestCase):
    def test_the_place_is_written_before_plasma_starts_and_not_after(self):
        text = (ROOT / "Containerfile").read_text()
        self.assertIn("COPY system/plasma-env/nizho-wallpaper.sh /etc/xdg/plasma-workspace/env/nizho-wallpaper.sh", text)
        self.assertNotIn("nizho-wallpaper-location.desktop", text)
        step = (ROOT / "system" / "plasma-env" / "nizho-wallpaper.sh").read_text()
        self.assertRegex(step, r"(?m)^timeout 5 /usr/libexec/nizho-wallpaper prepare </dev/null >/dev/null 2>&1 \|\| :$")
        for path in (ROOT / "system" / "autostart").glob("*.desktop"):
            self.assertNotIn("nizho-wallpaper", path.read_text(), path.name)

    def test_the_layout_and_the_helper_name_the_same_picture(self):
        self.assertIn("'" + AVIF + "'", LAYOUT.read_text())
        helper = (ROOT / "system" / "nizho-wallpaper").read_text()
        self.assertIn("AVIF=" + AVIF + "\n", helper)
        self.assertIn("EMERALD=$AVIF#emerald\n", helper)
        self.assertIn("var EMERALD = 'file://' + RIBBON + '#emerald';", LAYOUT.read_text())
        folder, image = ROOT / "desktop" / "wallpapers" / "dynamic", (ROOT / "Containerfile").read_text()
        for name in ("nizho-ribbon.avif", "emerald-waves.avif"):
            self.assertIn(b"plasma:dynamic-wallpaper-solar", (folder / name).read_bytes())
            self.assertIn("desktop/wallpapers/dynamic/" + name, image)
        self.assertIn('#emerald$/, ', (ROOT / "desktop" / "wallpapers" / "dynamic" / "patch-location.py").read_text())

    def test_light_and_dark_show_the_ribbon_at_the_same_place(self):
        """The still dark picture is cut in the Containerfile by the border that the other pictures lost in make-edges.py."""
        text = (ROOT / "desktop" / "wallpapers" / "reveal" / "make-edges.py").read_text()
        left, top, size = map(float, re.search(r"(?m)^LEFT, TOP, SIZE = ([\d.]+), ([\d.]+), ([\d.]+)", text).groups())
        cut = re.search(r"ribbon-dark\.png -crop (\d+)x(\d+)\+(\d+)\+(\d+) \+repage", (ROOT / "Containerfile").read_text())
        head = (ROOT / "desktop" / "wallpapers" / "ribbon-dark.png").read_bytes()[16:24]
        w, h = int.from_bytes(head[:4], "big"), int.from_bytes(head[4:], "big")
        for got, want in zip(map(int, cut.groups()), (w * size, h * size, w * left, h * top)):
            self.assertLess(abs(got - want), 1)


if __name__ == "__main__":
    unittest.main(verbosity=1)
