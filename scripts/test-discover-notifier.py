#!/usr/bin/env python3
"""Discover's update notifier does not start at sign-in. Runs the build step of the Containerfile on
copies of the autostart file; nothing outside a temporary folder is touched.

    python3 -I scripts/test-discover-notifier.py
"""
import configparser
import re
import subprocess
import tempfile
import unittest
from pathlib import Path

FILE = "org.kde.discover.notifier.desktop"
ENTRY = "[Desktop Entry]\nName=Discover\nExec=/usr/libexec/DiscoverNotifier --check-delay 20\nOnlyShowIn=KDE\n"


def step():
    """The RUN step that names the file, as the shell gets it."""
    text = (Path(__file__).resolve().parent.parent / "Containerfile").read_text()
    steps = [m.group(1) for m in re.finditer(r"^RUN ((?:.*\\\n)*.*)$", text, re.M) if FILE in m.group(1)]
    assert len(steps) == 1, f"{len(steps)} build steps name {FILE}"
    return steps[0]


class DiscoverNotifier(unittest.TestCase):
    def build(self, entry):
        with tempfile.TemporaryDirectory() as d:
            if entry is not None:
                (Path(d) / FILE).write_text(entry)
            r = subprocess.run(["sh", "-c", step().replace("/etc/xdg/autostart", d)], capture_output=True, text=True)
            return r.returncode, (Path(d) / FILE).read_text() if entry is not None else ""

    def test_the_notifier_is_hidden_from_autostart(self):
        code, text = self.build(ENTRY)
        self.assertEqual(code, 0)
        entry = configparser.ConfigParser(interpolation=None)
        entry.read_string(text)
        self.assertEqual(entry["Desktop Entry"]["Hidden"], "true")

    def test_a_file_that_moved_or_changed_shape_stops_the_build(self):
        self.assertNotEqual(self.build(None)[0], 0)
        # With a second group the new line would land in the wrong one.
        self.assertNotEqual(self.build(ENTRY + "[Desktop Action x]\nName=x\n")[0], 0)


if __name__ == "__main__":
    unittest.main()
