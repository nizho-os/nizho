#!/usr/bin/env python3
"""Check what the first-login script asks Plasma to do, offline.

    python3 -I scripts/test-plasma-firstrun.py

The real script runs with stand-ins for dbus-send (it records each script sent to Plasma) and a
fake home. The panel clean-up script it sends is then run under node against a fake list of
panels, to see which panels it removes. Skips the node part when node is missing.
"""
import os
import re
import shutil
import stat
import subprocess
import tempfile
import unittest
from pathlib import Path

SCRIPT = Path(__file__).resolve().parent.parent / "system" / "nizho-plasma-firstrun"

DBUS = """#!/bin/sh
# Answer "is plasmashell running" with yes; record every script sent to it.
for a in "$@"; do
  case "$a" in
    string:org.kde.plasmashell) echo "   boolean true"; exit 0 ;;
    string:*) printf '%s\\n----\\n' "${a#string:}" >> "$DBUS_RECORD" ;;
  esac
done
"""

STOCK = ["org.kde.plasma.kickoff", "org.kde.plasma.pager", "org.kde.plasma.icontasks",
         "org.kde.plasma.marginsseparator", "org.kde.plasma.systemtray", "org.kde.plasma.digitalclock",
         "org.kde.plasma.showdesktop"]


def appletsrc(panels):
    """panels: list of (location number, [widget plugins])."""
    out = []
    for i, (loc, widgets) in enumerate(panels, start=1):
        out.append(f"[Containments][{i}]\nformfactor=2\nlocation={loc}\nplugin=org.kde.panel\n")
        for j, w in enumerate(widgets, start=1):
            out.append(f"[Containments][{i}][Applets][{100 * i + j}]\nimmutability=1\nplugin={w}\n")
    return "\n".join(out)


class FirstRun(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory(prefix="nizho-firstrun-test-")
        self.addCleanup(self.tmp.cleanup)
        root = Path(self.tmp.name)
        self.home = root / "home"
        (self.home / ".config" / "autostart").mkdir(parents=True)
        (self.home / ".config" / "autostart" / "nizho-plasma-firstrun.desktop").write_text("[Desktop Entry]\n")
        self.bin = root / "bin"
        self.bin.mkdir()
        for name, body in (("dbus-send", DBUS), ("sleep", "#!/bin/sh\nexit 0\n")):
            f = self.bin / name
            f.write_text(body)
            f.chmod(f.stat().st_mode | stat.S_IXUSR)
        self.layout = root / "nizho-layout.js"
        self.layout.write_text("var nizhoLayout = 1;\n")
        self.record = root / "dbus.txt"

    def run_script(self, panels):
        (self.home / ".config" / "plasma-org.kde.plasma.desktop-appletsrc").write_text(appletsrc(panels))
        env = {"HOME": str(self.home), "PATH": f"{self.bin}:/usr/bin:/bin", "DBUS_RECORD": str(self.record),
               "NIZHO_LAYOUT": str(self.layout)}
        subprocess.run(["bash", str(SCRIPT)], env=env, capture_output=True, text=True, timeout=60)
        sent = self.record.read_text().split("----\n") if self.record.exists() else []
        return [s.strip() for s in sent if s.strip()]

    def test_a_desktop_without_the_nizho_bar_gets_the_whole_layout(self):
        sent = self.run_script([(4, STOCK)])
        self.assertEqual(sent, ["var nizhoLayout = 1;"])

    def test_a_nizho_desktop_with_only_its_top_bar_is_left_alone(self):
        sent = self.run_script([(3, ["org.nizho.launcher", "org.kde.plasma.digitalclock"])])
        self.assertEqual(sent, [])

    def test_a_stock_bottom_panel_beside_the_nizho_bar_gets_only_the_clean_up(self):
        sent = self.run_script([(3, ["org.nizho.launcher"]), (4, STOCK)])
        self.assertEqual(len(sent), 1)
        self.assertNotIn("nizhoLayout", sent[0])
        self.assertIn("p.remove()", sent[0])
        self.assertFalse((self.home / ".config" / "autostart" / "nizho-plasma-firstrun.desktop").exists())

    @unittest.skipUnless(shutil.which("node"), "node not installed")
    def test_the_clean_up_removes_only_stock_panels_off_the_top(self):
        sent = self.run_script([(3, ["org.nizho.launcher"]), (4, STOCK)])
        js = sent[0]
        harness = """
        var removed = [];
        function panel(name, location, types) {
          return { location: location, widgets: function () { return types.map(function (t) { return { type: t }; }); },
                   remove: function () { removed.push(name); } };
        }
        var STOCK = %s;
        var list = [
          panel('nizho bar', 'top', ['org.nizho.launcher', 'org.kde.plasma.digitalclock']),
          panel('stock bottom', 'bottom', STOCK),
          panel('stock left', 'left', STOCK),
          panel('stock copy on top', 'top', STOCK),
          panel('stock with a widget added', 'bottom', STOCK.concat(['org.kde.plasma.weather'])),
          panel('own bottom', 'bottom', ['org.kde.plasma.icontasks', 'org.kde.plasma.systemmonitor']),
          panel('own right', 'right', ['org.kde.plasma.kickoff', 'org.kde.plasma.folder']),
        ];
        function panels() { return list; }
        %s
        console.log(JSON.stringify(removed));
        """ % (repr(STOCK).replace("'", '"'), js)
        out = subprocess.run(["node", "-e", harness], capture_output=True, text=True, timeout=30)
        self.assertEqual(out.returncode, 0, out.stderr)
        self.assertEqual(out.stdout.strip(), '["stock bottom","stock left"]')

    def test_the_clean_up_script_fits_in_one_shell_argument(self):
        text = SCRIPT.read_text()
        js = re.search(r'^STOCK_PANEL_JS="(.*)"$', text, re.M).group(1)
        self.assertNotIn('"', js)
        self.assertNotIn("$", js)
        self.assertNotIn("`", js)


if __name__ == "__main__":
    unittest.main(verbosity=1)
