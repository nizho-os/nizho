#!/usr/bin/env python3
"""Test 81-nizho-unused-nvidia.rules with real udevadm on made-up devices.

bwrap puts a made-up /sys and only two rule files in front of `udevadm test`, so the computer's own devices are never
seen. The command that udev would run is then run on the same made-up files. Without bwrap or udevadm only the order of
the files is checked, and the rest is reported as skipped. What the kernel does with the setting needs a real laptop.
"""
import pathlib
import re
import shutil
import subprocess
import tempfile
import unittest

RULES = pathlib.Path(__file__).resolve().parent.parent / "system/udev/81-nizho-unused-nvidia.rules"
PORT = "devices/pci0000:00/0000:00:01.1"
# What systemd's 80-drivers.rules does with a new device.
DRIVERS = 'ACTION=="add", ENV{MODALIAS}=="?*", RUN{builtin}+="kmod load"\n'


class UnusedNvidia(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.root = pathlib.Path(folder.name)
        (self.root / "rules").mkdir()
        (self.root / "rules/80-drivers.rules").write_text(DRIVERS)
        shutil.copy(RULES, self.root / "rules")
        self.sys = self.root / "sys"
        for name in ("bus/pci", "class"):
            (self.sys / name).mkdir(parents=True)

    def device(self, path, **attributes):
        folder = self.sys / path
        (folder / "power").mkdir(parents=True)
        (folder / "subsystem").symlink_to("../" * len(pathlib.Path(path).parts) + "bus/pci")
        (folder / "uevent").write_text("MODALIAS=pci:test\n")
        (folder / "power/control").write_text("on\n")
        for name, value in attributes.items():
            if value is not None:
                (folder / name).write_text(value + "\n")
        return folder

    def control(self, driver="", action="add", port=("0x1022", "0x14ed"), **changes):
        """power/control of a made-up card after udev has seen it and has run what it wants to run."""
        if not (shutil.which("bwrap") and shutil.which("udevadm")):
            self.skipTest("needs bwrap and udevadm")
        self.device(PORT, vendor=port[0], device=port[1], **{"class": "0x060400"})
        given = {"vendor": "0x10de", "device": "0x28e0", "class": "0x030000", "boot_vga": "0"}
        card = self.device(f"{PORT}/0000:01:00.0", **given | changes)
        if driver:
            (self.sys / "bus/pci/drivers" / driver).mkdir(parents=True)
            (card / "driver").symlink_to(f"../../../../bus/pci/drivers/{driver}")
        box = ["bwrap", "--unshare-all", "--ro-bind", "/usr", "/usr", "--ro-bind", "/etc", "/etc", "--proc", "/proc",
               "--dev", "/dev", "--tmpfs", "/run", "--ro-bind", str(self.root / "rules"), "/usr/lib/udev/rules.d",
               "--bind", str(self.sys), "/sys", "--setenv", "SYSTEMD_DEVICE_VERIFY_SYSFS", "0"]
        for name in ("bin", "sbin", "lib", "lib64"):
            link = pathlib.Path("/", name)
            if link.is_symlink():
                box += ["--symlink", str(link.readlink()), str(link)]
        if subprocess.run([*box, "true"], capture_output=True).returncode:
            self.skipTest("bwrap may not make a sandbox here")
        done = subprocess.run([*box, "udevadm", "test", f"--action={action}", f"/sys/{PORT}/0000:01:00.0"],
                              capture_output=True, text=True)
        said = done.stdout + done.stderr
        self.assertEqual(done.returncode, 0, said)
        self.assertIn("81-nizho-unused-nvidia.rules", said)
        wanted = re.findall(r"^\s*RUN\{(?:builtin|program)\}\s*: (.*)$", said, re.M)
        if action == "add":
            self.assertIn("kmod load", wanted.pop(0), "the driver must be loaded before the check: " + said)
        for command in wanted:
            shell, flag, script = re.fullmatch(r"(\S+) (-c) '(.*)'", command).groups()
            subprocess.run([*box, shell, flag, script], check=True)
        return (card / "power/control").read_text().strip()

    def test_a_second_card_without_a_driver_may_sleep(self):
        self.assertEqual(self.control(), "auto")

    def test_a_3d_card_has_no_boot_vga_and_may_sleep(self):
        self.assertEqual(self.control(**{"class": "0x030200", "boot_vga": None}), "auto")

    def test_a_card_with_a_driver_keeps_the_setting_of_its_driver(self):
        for driver in ("nouveau", "nvidia", "vfio-pci"):
            with self.subTest(driver):
                self.setUp()
                self.assertEqual(self.control(driver=driver), "on")

    def test_the_card_that_shows_the_picture_stays_awake(self):
        self.assertEqual(self.control(boot_vga="1"), "on")

    def test_a_card_that_may_have_screens_stays_awake_when_the_kernel_does_not_say(self):
        self.assertEqual(self.control(boot_vga=None), "on")

    def test_other_makers_and_other_parts_are_left_alone(self):
        self.assertEqual(self.control(vendor="0x1002"), "on")
        self.setUp()
        self.assertEqual(self.control(**{"class": "0x040300", "boot_vga": None}), "on")

    def test_a_card_in_a_box_outside_is_left_alone(self):
        self.assertEqual(self.control(removable="removable"), "on")
        self.setUp()
        self.assertEqual(self.control(removable="fixed"), "auto")

    def test_the_intel_port_with_the_known_fault_is_left_alone(self):
        self.assertEqual(self.control(port=("0x8086", "0x1901")), "on")
        self.setUp()
        self.assertEqual(self.control(port=("0x8086", "0x460d")), "auto")

    def test_only_a_new_device_counts(self):
        self.assertEqual(self.control(action="change"), "on")

    def test_the_file_comes_after_the_one_that_loads_drivers(self):
        self.assertGreater(RULES.name, "80-drivers.rules")


if __name__ == "__main__":
    unittest.main()
