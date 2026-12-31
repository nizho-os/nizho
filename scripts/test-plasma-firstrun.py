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

ROOT = Path(__file__).resolve().parent.parent
SCRIPT = ROOT / "system" / "nizho-plasma-firstrun"

DBUS = """#!/bin/sh
# Answer "are the desktops there" from the question $READY_AT on, with the widgets of $LIVE; record every other script
# sent to Plasma. Before that Plasma is not there (nobody gets the script) or, with $EMPTY, has no desktop yet.
for a in "$@"; do
  case "$a" in
    string:*nizho-ready*) echo asked >> "$ASKED"
      if [ "$(wc -l < "$ASKED")" -lt "${READY_AT:-1}" ]; then
        [ -n "$EMPTY" ] && { echo '   string ""'; exit 0; }
        echo "Error org.freedesktop.DBus.Error.ServiceUnknown" >&2; exit 1
      fi
      echo "   string \"nizho-ready $LIVE\""; exit 0 ;;
    string:*) printf '%s\\n----\\n' "${a#string:}" >> "$DBUS_RECORD" ;;
  esac
done
"""

# nizho-panels.service is active for as many questions as $PANELS_FOR says; every call is noted.
SYSTEMCTL = """#!/bin/sh
echo "systemctl $*" >> "$CALLS"
[ "$(grep -c '^systemctl' "$CALLS")" -le "$PANELS_FOR" ]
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
        for name, body in (("dbus-send", DBUS), ("systemctl", SYSTEMCTL),
                           ("sleep", '#!/bin/sh\necho "sleep $*" >> "$CALLS"\n')):
            f = self.bin / name
            f.write_text(body)
            f.chmod(f.stat().st_mode | stat.S_IXUSR)
        self.layout = root / "nizho-layout.js"
        self.layout.write_text("var nizhoLayout = 1;\n")
        self.record = root / "dbus.txt"
        self.calls = root / "calls.txt"

    def run_script(self, panels, panels_for=0, **more):
        (self.home / ".config" / "plasma-org.kde.plasma.desktop-appletsrc").write_text(appletsrc(panels))
        env = {"HOME": str(self.home), "PATH": f"{self.bin}:/usr/bin:/bin", "DBUS_RECORD": str(self.record),
               "NIZHO_LAYOUT": str(self.layout),
               "CALLS": str(self.calls), "PANELS_FOR": str(panels_for), "ASKED": str(self.record.with_name("asked")), **more}
        self.done = subprocess.run(["bash", str(SCRIPT)], env=env, capture_output=True, text=True, timeout=60)
        sent = self.record.read_text().split("----\n") if self.record.exists() else []
        return [s.strip() for s in sent if s.strip()]

    def before_the_look(self):
        """The calls up to the 3 seconds that come before the look is applied."""
        calls = self.calls.read_text().splitlines()
        return calls[:calls.index("sleep 3")]

    def test_it_lets_nizho_panels_end_first(self):
        ask = "systemctl --user --quiet is-active nizho-panels.service"
        self.run_script([(4, STOCK)], panels_for=3)
        self.assertEqual(self.before_the_look(), [ask, "sleep 0.5"] * 3 + [ask])

    def test_it_does_not_wait_for_nizho_panels_for_ever(self):
        self.assertEqual(self.run_script([(4, STOCK)], panels_for=1000), ["var nizhoReshape = true; var nizhoLayout = 1;"])
        self.assertEqual(self.before_the_look().count("sleep 0.5"), 60)

    def test_the_session_does_not_wait_for_nizho_panels_to_end(self):
        unit = (ROOT / "desktop/panels/nizho-panels.service").read_text()
        self.assertIn("WantedBy=plasma-workspace.target", unit)
        self.assertEqual(re.findall(r"^Type=(.*)$", unit, re.M), ["exec"])
        self.assertNotIn("RemainAfterExit", unit)      # a new screen starts it again

    def entry(self):
        return (self.home / ".config" / "autostart" / "nizho-plasma-firstrun.desktop").exists()

    def test_a_desktop_that_takes_long_still_gets_the_layout(self):
        """30 s until Plasma is there, or until it has its desktops: more than the 20 s this once waited."""
        for empty in ("", "1"):
            with self.subTest(empty=empty):
                self.record.unlink(missing_ok=True)
                self.record.with_name("asked").unlink(missing_ok=True)
                sent = self.run_script([(4, STOCK)], READY_AT="60", EMPTY=empty)
                self.assertEqual(sent, ["var nizhoReshape = true; var nizhoLayout = 1;"])
                self.assertEqual(self.done.returncode, 0)
                self.assertGreaterEqual(self.record.with_name("asked").read_text().count("asked"), 60)

    def test_a_desktop_that_never_answers_is_set_up_at_the_next_sign_in(self):
        for empty in ("", "1"):
            with self.subTest(empty=empty):
                self.record.with_name("asked").unlink(missing_ok=True)
                self.assertEqual(self.run_script([(4, STOCK)], READY_AT="100000", EMPTY=empty), [])
                self.assertNotEqual(self.done.returncode, 0)
                self.assertTrue(self.entry(), "the one-shot entry stays until the work is done")
        self.record.with_name("asked").unlink()
        self.assertEqual(len(self.run_script([(4, STOCK)])), 1)
        self.assertFalse(self.entry())

    def test_a_desktop_that_never_answers_is_not_tried_for_ever(self):
        codes = []
        for _ in range(3):
            self.run_script([(4, STOCK)], READY_AT="100000")
            codes.append((self.done.returncode, self.entry()))
        self.assertEqual(codes, [(1, True), (1, True), (0, False)])
        self.assertFalse((self.home / ".local/state/nizho/firstrun-tries").exists())

    def test_a_new_desktop_whose_file_is_not_written_yet_is_left_alone(self):
        sent = self.run_script([], LIVE="org.nizho.launcher org.kde.plasma.systemtray")
        self.assertEqual(sent, [])
        self.assertFalse(self.entry())

    def test_a_desktop_without_the_nizho_bar_gets_the_whole_layout(self):
        sent = self.run_script([(4, STOCK)])
        self.assertEqual(sent, ["var nizhoReshape = true; var nizhoLayout = 1;"])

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
