#!/usr/bin/env python3
"""The image takes the rule out of steam-devices that lets every program of the signed-in person act as a keyboard."""
import re
import shlex
import subprocess
import tempfile
import unittest
from pathlib import Path

STEP = re.search(r"^RUN (r=/usr/lib/udev/rules\.d/60-steam-input\.rules;.*?[^\\])$",
                 (Path(__file__).resolve().parents[1] / "Containerfile").read_text(), re.M | re.S)[1]
PAD = 'SUBSYSTEMS=="usb", ATTRS{idVendor}=="28de", MODE="0660", TAG+="uaccess"\n'
TODAY = 'KERNEL=="uinput", SUBSYSTEM=="misc", TAG+="uaccess", OPTIONS+="static_node=uinput"\n'


class SteamDevicesTest(unittest.TestCase):
    def step(self, text):
        """What is left of the rules, and what the build says."""
        with tempfile.TemporaryDirectory() as folder:
            file = Path(folder, "input.rules")
            if text is not None:
                file.write_text(text)
            result = subprocess.run(["sh", "-ec", STEP.replace("/usr/lib/udev/rules.d/60-steam-input.rules", shlex.quote(str(file)))],
                                    capture_output=True, text=True)
            self.assertEqual(result.returncode, 0, "no part of ours stops the build: " + result.stderr)
            return (file.read_text() if file.exists() else None), result.stdout

    def test_only_the_rule_for_uinput_goes(self):
        self.assertEqual(self.step(PAD + TODAY + PAD), (PAD + PAD, ""))

    def test_a_rule_written_in_a_new_way_takes_the_file_out(self):
        for line in ('SUBSYSTEM=="misc", KERNEL=="uinput", TAG+="uaccess"\n', 'ACTION=="add", ENV{DEVNAME}=="/dev/uinput", MODE="0666"\n'):
            with self.subTest(line):
                left, said = self.step(PAD + line)
                self.assertIsNone(left)
                self.assertIn("::warning::", said)

    def test_a_missing_file_does_not_stop_the_build(self):
        self.assertEqual(self.step(None), (None, ""))


if __name__ == "__main__":
    unittest.main()
