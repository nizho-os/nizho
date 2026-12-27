#!/usr/bin/env python3
"""The sound system does not ask networks for AirPlay speakers. The build step of the Containerfile runs on
copies in a temporary folder. Where PipeWire is installed, it is started for a moment with these files only,
in a runtime folder of its own and with no way to a session or system bus; no sound device is opened.

    python3 -I scripts/test-no-airplay.py
"""
import re
import shutil
import subprocess
import tempfile
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
OURS = ROOT / "system" / "pipewire-no-airplay.conf"
CONTAINERFILE = (ROOT / "Containerfile").read_text()
SHARE = "/usr/share/pipewire"
TARGET = f"{SHARE}/pipewire.conf.d/60-nizho-no-airplay.conf"
# Fedora 44, package pipewire-config-raop: pipewire.conf.d/50-raop.conf, a link to pipewire.conf.avail/50-raop.conf.
FEDORA = """context.modules = [
    # Use mDNS to detect and load module-raop-sink
    { name = libpipewire-module-raop-discover
        condition = [ { module.raop = !false } ]
    }
]
"""
SMALL = """context.properties = { support.dbus = true }
context.spa-libs = { support.* = support/libspa-support }
context.modules = [ { name = libpipewire-module-protocol-native } ]
"""


def step():
    steps = [m for m in re.finditer(r"^RUN ((?:.*\\\n)*.*)$", CONTAINERFILE, re.M) if "raop-discover" in m.group(1)]
    assert len(steps) == 1, f"{len(steps)} build steps check for the speaker search"
    return steps[0].group(1), steps[0].start()


class NoAirplay(unittest.TestCase):
    def files(self, fedora=FEDORA, ours=True):
        tmp = tempfile.TemporaryDirectory(prefix="nizho-raop-")
        self.addCleanup(tmp.cleanup)
        d = Path(tmp.name)
        for name in ("pipewire.conf.d", "pipewire.conf.avail"):
            (d / name).mkdir()
        (d / "pipewire.conf").write_text(SMALL)
        if fedora is not None:
            (d / "pipewire.conf.avail/50-raop.conf").write_text(fedora)
            (d / "pipewire.conf.d/50-raop.conf").symlink_to("../pipewire.conf.avail/50-raop.conf")
        if ours:
            shutil.copy(OURS, d / "pipewire.conf.d" / Path(TARGET).name)
        return d

    def build(self, d):
        return subprocess.run(["sh", "-c", step()[0].replace(SHARE, str(d))], capture_output=True, text=True, timeout=30).returncode

    def test_the_image_installs_our_file_and_checks_it_afterwards(self):
        self.assertIn(f"COPY system/{OURS.name} {TARGET}\n", CONTAINERFILE)
        self.assertGreater(step()[1], CONTAINERFILE.index("\nCOPY --from=files / /"))
        self.assertEqual(self.build(self.files()), 0)
        self.assertNotEqual(self.build(self.files(ours=False)), 0)

    def test_an_image_without_fedoras_file_still_builds(self):
        self.assertEqual(self.build(self.files(fedora=None)), 0)

    def test_a_search_our_file_cannot_switch_off_stops_the_build(self):
        self.assertNotEqual(self.build(self.files(FEDORA.replace("        condition = [ { module.raop = !false } ]\n", ""))), 0)
        d = self.files()
        (d / "pipewire.conf.d/70-other.conf").write_text("context.modules = [ { name = libpipewire-module-raop-discover } ]\n")
        self.assertNotEqual(self.build(d), 0, "a second file that starts the search")

    @unittest.skipUnless(shutil.which("pipewire"), "PipeWire is not installed here")
    def test_pipewire_leaves_the_module_out(self):
        def asked(d):
            with tempfile.TemporaryDirectory(prefix="nizho-raop-run-") as run:
                Path(run).chmod(0o700)
                nowhere = "unix:path=/nonexistent"
                env = {"PATH": "/usr/bin:/bin", "HOME": run, "XDG_RUNTIME_DIR": run, "PIPEWIRE_CONFIG_DIR": str(d), "PIPEWIRE_DEBUG": "3",
                       "DBUS_SYSTEM_BUS_ADDRESS": nowhere, "DBUS_SESSION_BUS_ADDRESS": nowhere}
                r = subprocess.run(["timeout", "2", "pipewire"], env=env, capture_output=True, text=True, timeout=20)
                self.assertIn("libpipewire-module-protocol-native", r.stderr + r.stdout, "it read these files")
                return bool(re.search(r"load_module\(\).*raop-discover", r.stderr + r.stdout))
        self.assertTrue(asked(self.files(ours=False)), "Fedora's file alone starts the search")
        self.assertFalse(asked(self.files()))


if __name__ == "__main__":
    unittest.main()
