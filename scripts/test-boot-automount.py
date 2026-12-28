#!/usr/bin/env python3
"""Check that the image switches off the systemd generator that can keep an update from applying. Offline, unprivileged.

    python3 -I scripts/test-boot-automount.py

systemd-gpt-auto-generator can put an automount for the EFI partition on /boot, and ostree 2026.4 then
cannot write there at the restart that applies an update. A link to /dev/null with the generator's name in
/etc/systemd/system-generators keeps systemd from running it (systemd.generator(7)). This test runs the
Containerfile's own commands for that folder in an empty one and looks at what is left. It does not show that
an update applies: that needs a virtual machine.
"""
import os
import re
import subprocess
import tempfile
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
NAME = "systemd-gpt-auto-generator"
FOLDER = "etc/systemd/system-generators"
SHIPPED = Path("/usr/lib/systemd/system-generators")


def final_stage(text):
    """The instructions after the last FROM, each on one line, without comments."""
    lines = [line for line in text.splitlines() if not line.lstrip().startswith("#")]
    steps = re.sub(r"\\\n", " ", "\n".join(lines)).splitlines()
    start = max(i for i, step in enumerate(steps) if step.startswith("FROM "))
    return steps[start + 1:]


def left_in_image(text):
    """What the commands for the generators' folder leave there: {name: link target}."""
    with tempfile.TemporaryDirectory() as tmp:
        for step in final_stage(text):
            if "system-generators" not in step:
                continue
            if not step.startswith("RUN "):
                raise AssertionError(f"not a RUN line, look at it by hand: {step}")
            command = step[4:].replace("/etc/", f"{tmp}/etc/")
            if "/usr/" in command:
                raise AssertionError(f"this test must not write to /usr: {step}")
            subprocess.run(["sh", "-ec", command], check=True, env={"PATH": "/usr/bin:/bin"})
        folder = Path(tmp) / FOLDER
        return {p.name: os.readlink(p) if p.is_symlink() else None for p in folder.iterdir()} if folder.is_dir() else {}


class BootAutomountTest(unittest.TestCase):
    def test_the_generator_is_off_in_the_image(self):
        self.assertEqual(left_in_image((ROOT / "Containerfile").read_text()).get(NAME), "/dev/null")

    def test_only_links_that_switch_a_generator_off_are_added(self):
        self.assertEqual(set(left_in_image((ROOT / "Containerfile").read_text()).values()), {"/dev/null"})

    @unittest.skipUnless(SHIPPED.is_dir(), "no systemd here")
    def test_systemd_has_a_generator_with_this_name(self):
        self.assertTrue((SHIPPED / NAME).exists(), f"{NAME} has another name now: the link does nothing")

    def test_a_missing_misspelt_or_removed_link_is_noticed(self):
        good = f"FROM a\nRUN mkdir -p /{FOLDER} && \\\n    ln -sf /dev/null /{FOLDER}/{NAME}\n"
        self.assertEqual(left_in_image(good), {NAME: "/dev/null"})
        for bad in ("FROM a\nRUN true\n", good.replace("gpt-auto", "gpt-atuo"), good + f"RUN rm /{FOLDER}/{NAME}\n",
                    good + "FROM b\nRUN true\n", good.replace("ln -sf", "echo ln -sf")):
            self.assertNotIn(NAME, left_in_image(bad), bad)


if __name__ == "__main__":
    unittest.main()
