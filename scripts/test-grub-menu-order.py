#!/usr/bin/env python3
"""Check where the boot menu lists Windows, offline.

    python3 -I scripts/test-grub-menu-order.py

bootupd builds grub.cfg from numbered drop-ins: 10_blscfg.cfg lists the Nizho entries,
30_uefi-firmware.cfg adds "UEFI Firmware Settings" and 41_custom.cfg reads custom.cfg, where the
installer puts the Windows entry. So Windows came last, below the firmware entry. These tests run
the real nizho-grub-theme code on a grub.cfg laid out like an installed one and follow the order
in which GRUB would meet the entries. They do not start GRUB: the VM check does.
"""
import importlib.machinery
import importlib.util
import re
import shutil
import subprocess
import sys
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
THEME = ROOT / "desktop" / "grub-theme-nizho"
loader = importlib.machinery.SourceFileLoader("nizho_grub_theme", str(THEME / "nizho-grub-theme"))
spec = importlib.util.spec_from_loader("nizho_grub_theme", loader)
tool = importlib.util.module_from_spec(spec)
sys.dont_write_bytecode = True
loader.exec_module(tool)

MENU = (THEME / "12_nizho_menu.cfg").read_text()
CUSTOM = (THEME / "41_custom.cfg").read_text()
# What bootupd ships as 41_custom.cfg (the block an installed grub.cfg has today).
BOOTUPD_CUSTOM = "if [ -f $prefix/custom.cfg ]; then\n  source $prefix/custom.cfg\nfi\n"
OLD_MENU = MENU[:MENU.index("# BEGIN custom-first")]


def installed(menu=OLD_MENU, custom=BOOTUPD_CUSTOM, with_custom_block=True):
    """A grub.cfg in bootupd's layout, with stand-ins for the drop-ins that are not ours."""
    parts = [("10_blscfg.cfg", "blscfg\n"), ("12_nizho_menu.cfg", menu),
             ("14_menu_show_once.cfg", "set x=1\n"),
             ("30_uefi-firmware.cfg", "menuentry 'UEFI Firmware Settings' { fwsetup }\n")]
    if with_custom_block:
        parts.append(("41_custom.cfg", custom))
    return "set pager=1\n" + "".join(tool.block(n, b) for n, b in parts)


def listing(cfg):
    """The order in which GRUB meets the entries. custom.cfg holds Windows. Follows only what
    these files use: an `if` on nizho_custom_listed, `set` of it, `source` of custom.cfg."""
    out, listed, skip = [], False, 0
    for line in (l.strip() for l in cfg.splitlines()):
        if line.startswith('if [ "$nizho_custom_listed" != "1" ]') and listed:
            skip = 1
            continue
        if skip:
            skip += line.startswith("if ") - (line == "fi")
            continue
        if line == "blscfg":
            out.append("Nizho")
        elif line.startswith("menuentry 'UEFI Firmware Settings'"):
            out.append("UEFI Firmware Settings")
        elif re.fullmatch(r'source "?\$prefix/custom\.cfg"?', line):
            out.append("Windows")
        elif line == "set nizho_custom_listed=1":
            listed = True
    return out


class MenuOrder(unittest.TestCase):
    def test_an_installed_system_lists_windows_last_before_the_change(self):
        self.assertEqual(listing(installed()), ["Nizho", "UEFI Firmware Settings", "Windows"])

    def test_windows_comes_directly_after_nizho_once(self):
        new = tool.updated_config(installed(), MENU, CUSTOM)
        self.assertEqual(listing(new), ["Nizho", "Windows", "UEFI Firmware Settings"])
        # A fresh install has the same text, but for the picture of the firmware line: bootupd joins the same drop-ins.
        self.assertEqual(new.replace(" --class efi", ""), installed(MENU, CUSTOM))
        self.assertEqual(tool.updated_config(installed(MENU, CUSTOM), MENU, CUSTOM), new)
        self.assertEqual(tool.updated_config(new, MENU, CUSTOM), new, "a second run changes nothing")

    def test_without_a_custom_block_to_replace_windows_is_never_listed_twice(self):
        # No 41_custom.cfg block (changed by hand, or a layout we do not know): nothing early.
        cfg = installed(with_custom_block=False) + "if [ -f $prefix/custom.cfg ]; then\n  source $prefix/custom.cfg\nfi\n"
        new = tool.updated_config(cfg, MENU, CUSTOM)
        self.assertEqual(listing(new), ["Nizho", "UEFI Firmware Settings", "Windows"])
        self.assertNotIn("nizho_custom_listed", new)

    def test_going_back_to_an_older_image_keeps_windows_in_the_menu(self):
        # The older image's service puts back its own 12 block and leaves our 41 block.
        new = tool.updated_config(installed(), MENU, CUSTOM)
        back = new.replace(tool.find_block(new, "12_nizho_menu.cfg"), tool.block("12_nizho_menu.cfg", OLD_MENU))
        self.assertEqual(listing(back), ["Nizho", "UEFI Firmware Settings", "Windows"])

    def test_the_drop_ins_leave_the_entries_of_other_systems_to_custom_cfg(self):
        for text in (MENU, CUSTOM):
            self.assertNotIn("bootmgfw", text)
            self.assertNotIn("menuentry", text)
        apply = (ROOT / "nizho-install" / "src" / "apply.rs").read_text()
        self.assertIn('format!("{BOOT_RW}/grub2/custom.cfg")', apply)

    def test_no_nizho_block_means_grub_cfg_is_left_alone(self):
        self.assertIsNone(tool.updated_config("set pager=1\nblscfg\n", MENU, CUSTOM))

    def test_the_drop_ins_are_valid_grub_script(self):
        check = shutil.which("grub2-script-check") or shutil.which("grub-script-check")
        if not check:
            self.skipTest("no grub-script-check here")
        for text in (MENU, CUSTOM, tool.updated_config(installed(), MENU, CUSTOM)):
            r = subprocess.run([check], input=text.encode(), capture_output=True)
            self.assertEqual(r.returncode, 0, r.stderr.decode())

    def test_the_image_installs_both_drop_ins_and_checks_bootupd_first(self):
        cf = (ROOT / "Containerfile").read_text()
        d = "/usr/lib/bootupd/grub2-static/configs.d/"
        guard = cf.index("grep -v 12_nizho_menu.cfg")
        copy = cf.index(f"COPY desktop/grub-theme-nizho/41_custom.cfg {d}41_custom.cfg")
        self.assertLess(cf.index(f"COPY desktop/grub-theme-nizho/12_nizho_menu.cfg {d}12_nizho_menu.cfg"), guard)
        self.assertLess(guard, copy)


if __name__ == "__main__":
    unittest.main()
