#!/usr/bin/env python3
"""Which apps the Ribbon Dock starts with, from its own settings file.

    cmake -S desktop/nizho-ribbon-dock -B BUILD && cmake --build BUILD
    python3 -I scripts/test-dock-pins.py BUILD/nizho-ribbon-dock

The real dock runs without a screen (offscreen), with its own home, runtime folder and session bus, and is
stopped as soon as it has said which pins it read. Without a dock or a dbus-daemon it prints SKIP.
"""
import json
import os
import shutil
import subprocess
import sys
import tempfile
import threading
import unittest
from pathlib import Path

DOCK = None
CONF = Path(__file__).resolve().parent.parent / "desktop" / "crystal-dock" / "panel_1.conf"


class DockPins(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory(prefix="nizho-pins-")
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name)
        for d in ("home/.config", "run", "data/applications"):
            (self.root / d).mkdir(parents=True)
        (self.root / "run").chmod(0o700)
        for line in CONF.read_text().splitlines():
            if line.startswith("launchers="):
                self.defaults = line.split("=", 1)[1].strip('"').split(";")
        for app in self.defaults + ["mine"]:
            (self.root / "data/applications" / f"{app}.desktop").write_text("[Desktop Entry]\nType=Application\nName=x\nExec=true\n")
        (self.root / "bus.conf").write_text(
            f'<busconfig><type>session</type><listen>unix:dir={self.root}/run</listen><policy context="default">'
            '<allow send_destination="*" eavesdrop="true"/><allow eavesdrop="true"/><allow own="*"/></policy></busconfig>')

    def pins(self, rc=None, classic=None):
        config = self.root / "home/.config"
        if rc is not None:
            (config / "nizho-ribbon-dockrc").write_text(rc)
        if classic is not None:
            (config / "crystal-dock/KDE").mkdir(parents=True)
            (config / "crystal-dock/KDE/panel_1.conf").write_text(f'[General]\nlaunchers="{classic}"\n')
        env = {"PATH": "/usr/bin:/bin", "HOME": str(self.root / "home"), "XDG_RUNTIME_DIR": str(self.root / "run"),
               "XDG_DATA_DIRS": str(self.root / "data"), "LANG": "C.UTF-8", "QT_QPA_PLATFORM": "offscreen"}
        p = subprocess.Popen(["dbus-run-session", f"--config-file={self.root}/bus.conf", "--", DOCK, "--trace"],
                             env=env, stdout=subprocess.DEVNULL, stderr=subprocess.PIPE, text=True, start_new_session=True)
        late = threading.Timer(20, lambda: os.killpg(p.pid, 9))
        late.start()
        try:
            for line in p.stderr:
                if line.startswith("J ") and (said := json.loads(line[2:])).get("ev") == "start":
                    return [u.removeprefix("applications:").removesuffix(".desktop") for u in said["pins"].split()]
        finally:
            late.cancel()
            try:
                os.killpg(p.pid, 9)
            except ProcessLookupError:
                pass
            p.wait()
            p.stderr.close()
        self.fail("the dock never said which pins it read")

    def test_a_new_account_gets_the_pins_of_the_image(self):
        self.assertEqual(self.pins(), self.defaults)

    def test_an_account_that_had_classic_keeps_its_pins(self):
        self.assertEqual(self.pins(classic="mine"), ["mine"])

    def test_own_pins_are_kept(self):
        self.assertEqual(self.pins("[General]\nPins=mine\n", classic=self.defaults[0]), ["mine"])

    def test_a_dock_whose_last_pin_was_removed_stays_empty(self):
        self.assertEqual(self.pins("[General]\nPins=\n"), [])
        self.assertEqual(self.pins("[General]\nPins=\n", classic="mine"), [])

    def test_a_file_without_pins_is_a_first_start(self):
        self.assertEqual(self.pins("[General]\nPosition=Left\n"), self.defaults)


if __name__ == "__main__":
    if len(sys.argv) < 2 or not os.access(sys.argv[1], os.X_OK) or not shutil.which("dbus-run-session"):
        print("SKIP: needs a built nizho-ribbon-dock and dbus-run-session")
        sys.exit(0)
    DOCK = os.path.abspath(sys.argv.pop(1))
    unittest.main()
