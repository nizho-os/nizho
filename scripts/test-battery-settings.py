#!/usr/bin/env python3
"""Checks the battery settings and runs their two Containerfile RUN steps against a fake image tree."""
import configparser
import os
import re
import subprocess
import tempfile
import tomllib
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
CONTAINERFILE = (ROOT / "Containerfile").read_text()
PPD = """[main]
default=balanced
battery_detection=true

[profiles]
power-saver=powersave
balanced=balanced
performance=throughput-performance

[battery]
balanced=balanced-battery
"""


def run_step(start):
    """The shell command of the one RUN step that begins with `start`."""
    steps = [m for m in re.findall(r"^RUN (.*(?:(?<=\\)\n.*)*)", CONTAINERFILE, re.M) if m.startswith(start)]
    assert len(steps) == 1, f"expected one RUN step starting with {start!r}, found {len(steps)}"
    return steps[0].replace("\\\n", " ")


def read_ini(text):
    parser = configparser.ConfigParser(delimiters=("=",), inline_comment_prefixes=("#",))
    parser.optionxform = str
    parser.read_string(text)
    return {name: dict(parser[name]) for name in parser.sections()}


class Settings(unittest.TestCase):
    def test_files_are_copied_into_the_image(self):
        for source, target in (
                ("system/kernel/30-nizho-battery.toml", "/usr/lib/bootc/kargs.d/30-nizho-battery.toml"),
                ("system/kernel/70-nizho-battery.conf", "/usr/lib/sysctl.d/70-nizho-battery.conf"),
                ("system/tuned/nizho-balanced-battery/tuned.conf",
                 "/usr/lib/tuned/profiles/nizho-balanced-battery/tuned.conf"),
                ("system/tuned/nizho-powersave/tuned.conf", "/usr/lib/tuned/profiles/nizho-powersave/tuned.conf")):
            self.assertIn(f"\nCOPY {source} {target}\n", CONTAINERFILE)

    def test_sysctl_file_sets_only_the_watchdog(self):
        lines = (ROOT / "system/kernel/70-nizho-battery.conf").read_text().splitlines()
        self.assertEqual([x for x in lines if x and not x.startswith("#")], ["kernel.nmi_watchdog = 0"])

    def test_boot_argument_is_added_without_replacing_others(self):
        data = tomllib.loads((ROOT / "system/kernel/30-nizho-battery.toml").read_text())
        self.assertEqual(data, {"kargs": ["workqueue.power_efficient=1"]})
        others = [a for f in (ROOT / "system/kernel").glob("*.toml") if f.name != "30-nizho-battery.toml"
                  for a in tomllib.loads(f.read_text())["kargs"]]
        self.assertFalse([a for a in others if a.startswith("workqueue.")])

    def test_power_saver_adds_only_the_graphics_setting_to_fedoras(self):
        profile = read_ini((ROOT / "system/tuned/nizho-powersave/tuned.conf").read_text())
        balanced = read_ini((ROOT / "system/tuned/nizho-balanced-battery/tuned.conf").read_text())
        self.assertEqual(set(profile), {"main", "sysfs"})
        self.assertEqual(profile["main"]["include"], "powersave")
        self.assertEqual(profile["sysfs"], balanced["sysfs"])

    def test_profile_adds_only_two_settings_to_fedoras(self):
        profile = read_ini((ROOT / "system/tuned/nizho-balanced-battery/tuned.conf").read_text())
        self.assertEqual(set(profile), {"main", "sysctl", "sysfs"})
        self.assertEqual(profile["main"]["include"], "balanced-battery")
        self.assertEqual(profile["sysctl"], {"vm.dirty_writeback_centisecs": "1500"})
        self.assertEqual(profile["sysfs"], {
            "/sys/class/drm/card*/gt/gt*/slpc_power_profile": "power_saving",
            "/sys/class/drm/card*/device/tile*/gt*/freq0/power_profile": "power_saving"})


class BuildSteps(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name)
        self.write("etc/tuned/ppd.conf", PPD)
        self.write("etc/sysctl.d/00-nizho-quiet.conf", "kernel.printk = 1 4 1 7\n")
        self.write("usr/lib/sysctl.d/70-nizho-battery.conf", "kernel.nmi_watchdog = 0\n")
        self.write("usr/lib/tuned/profiles/balanced-battery/tuned.conf", "[main]\ninclude=balanced\n")
        self.write("usr/lib/tuned/profiles/powersave/tuned.conf", "[sysctl]\nkernel.nmi_watchdog=0\n")
        self.write("usr/lib/udev/rules.d/60-autosuspend.rules", "\n")
        self.write("usr/lib/udev/hwdb.d/60-autosuspend-chromiumos.hwdb", "\n")
        # A fake rpm: every package is installed except the one named in MISSING.
        self.write("bin/rpm", '#!/bin/sh\nshift\nfor p in "$@"; do [ "$p" != "$MISSING" ] || exit 1; done\n')
        (self.root / "bin/rpm").chmod(0o755)

    def write(self, name, text):
        path = self.root / name
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(text)

    def step(self, start, missing=""):
        command = run_step(start).replace("/etc/", f"{self.root}/etc/").replace("/usr/", f"{self.root}/usr/")
        env = {"PATH": f"{self.root}/bin:{os.environ['PATH']}", "MISSING": missing}
        return subprocess.run(["sh", "-c", command], env=env, capture_output=True, text=True, timeout=20).returncode

    def ppd(self):
        return read_ini((self.root / "etc/tuned/ppd.conf").read_text())

    def test_only_the_battery_section_changes(self):
        before = self.ppd()
        self.assertEqual(self.step("sed -i '/^\\[battery"), 0)
        after = self.ppd()
        self.assertEqual(after.pop("battery"), {"balanced": "nizho-balanced-battery", "power-saver": "nizho-powersave"})
        before.pop("battery")
        self.assertEqual(after, before)

    def test_build_stops_when_fedoras_line_changed(self):
        self.write("etc/tuned/ppd.conf", PPD.replace("balanced=balanced-battery", "balanced=something-else"))
        self.assertNotEqual(self.step("sed -i '/^\\[battery"), 0)

    def test_build_stops_when_fedora_maps_power_saver_on_battery_itself(self):
        self.write("etc/tuned/ppd.conf", PPD + "power-saver=something-else\n")
        self.assertNotEqual(self.step("sed -i '/^\\[battery"), 0)

    def test_build_stops_when_a_base_profile_is_gone(self):
        for base in ("balanced-battery", "powersave"):
            with self.subTest(base=base):
                self.write("etc/tuned/ppd.conf", PPD)
                path = self.root / f"usr/lib/tuned/profiles/{base}/tuned.conf"
                text = path.read_text()
                path.unlink()
                self.assertNotEqual(self.step("sed -i '/^\\[battery"), 0)
                path.write_text(text)

    def test_build_stops_when_something_turns_the_watchdog_on(self):
        for name, line in (("usr/lib/sysctl.d/99-other.conf", "kernel.nmi_watchdog = 1\n"),
                           ("etc/sysctl.d/99-other.conf", "-kernel/nmi_watchdog=1\n"),
                           ("usr/lib/tuned/profiles/other/tuned.conf", "[sysctl]\nkernel.nmi_watchdog=1\n")):
            with self.subTest(name=name):
                self.write("etc/tuned/ppd.conf", PPD)
                self.write(name, line)
                self.assertNotEqual(self.step("sed -i '/^\\[battery"), 0)
                (self.root / name).unlink()

    def test_power_parts_present(self):
        self.assertEqual(self.step("rpm -q tuned-ppd "), 0)

    def test_build_stops_when_a_power_part_is_missing(self):
        for package in ("tuned-ppd", "intel-lpmd", "thermald", "libva-intel-media-driver"):
            with self.subTest(package=package):
                self.assertNotEqual(self.step("rpm -q tuned-ppd ", missing=package), 0)
        (self.root / "usr/lib/udev/hwdb.d/60-autosuspend-chromiumos.hwdb").unlink()
        self.assertNotEqual(self.step("rpm -q tuned-ppd "), 0)


if __name__ == "__main__":
    unittest.main()
