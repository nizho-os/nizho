#!/usr/bin/env python3
"""Fedora units that contact somebody without need stay off. Each build step of the Containerfile runs
in a temporary folder, with the real `systemctl --root` on a copy of what Fedora ships (unit, preset,
link); nothing on this computer is touched.

    python3 -I scripts/test-quiet-units.py
"""
import re
import shutil
import subprocess
import tempfile
import unittest
from pathlib import Path

CONTAINERFILE = (Path(__file__).resolve().parent.parent / "Containerfile").read_text()
ROOT_KEY = "unbound-anchor.timer"
FEDORA_APPS = "flatpak-add-fedora-repos.service"
UNITS = {
    ROOT_KEY: ("timers.target", "[Timer]\nOnCalendar=daily\n"),
    FEDORA_APPS: ("multi-user.target", "[Service]\nType=oneshot\nExecStart=/usr/bin/flatpak remote-add --system --if-not-exists "
                  "fedora oci+https://registry.fedoraproject.org\n"),
}


def step(unit):
    """The RUN step that turns the unit off, as the shell gets it, and where it stands."""
    steps = [m for m in re.finditer(r"^RUN ((?:.*\\\n)*.*)$", CONTAINERFILE, re.M) if f"systemctl disable {unit}" in m.group(1)]
    assert len(steps) == 1, f"{len(steps)} build steps turn {unit} off"
    return steps[0].group(1), steps[0].start()


@unittest.skipUnless(shutil.which("systemctl"), "systemctl is not installed here")
class QuietUnits(unittest.TestCase):
    def image(self, unit):
        """An image as Fedora's packages leave it: the unit is there, its preset says on, and it is on."""
        tmp = tempfile.TemporaryDirectory(prefix="nizho-quiet-")
        self.addCleanup(tmp.cleanup)
        root = Path(tmp.name)
        target, body = UNITS[unit]
        units, presets, key = root / "usr/lib/systemd/system", root / "usr/lib/systemd/system-preset", root / "etc/unbound"
        for d in (units, presets, key, root / "bin"):
            d.mkdir(parents=True)
        (units / unit).write_text(f"[Unit]\nDescription=x\n\n{body}\n[Install]\nWantedBy={target}\n")
        (units / target).write_text("[Unit]\nDescription=x\n")
        (presets / "90-default.preset").write_text(f"enable {unit}\n")
        (presets / "99-default-disable.preset").write_text("disable *\n")
        (key / "dnssec-root.key").write_text(". IN DS 1 8 2 00\n")
        self.systemctl(root, "enable", unit)
        self.assertEqual(self.state(root, unit), "enabled", "the copy starts out the way Fedora ships it")
        return root

    def systemctl(self, root, *args):
        return subprocess.run([shutil.which("systemctl"), f"--root={root}", *args], capture_output=True, text=True, timeout=30)

    def state(self, root, unit):
        return self.systemctl(root, "is-enabled", unit).stdout.strip()

    def build(self, root, unit):
        fake = root / "bin/systemctl"
        fake.write_text(f"#!/bin/sh\nexec {shutil.which('systemctl')} --root='{root}' \"$@\"\n")
        fake.chmod(0o755)
        script = step(unit)[0].replace("/usr/lib/systemd/", f"{root}/usr/lib/systemd/").replace("/etc/unbound/", f"{root}/etc/unbound/")
        return subprocess.run(["sh", "-c", script], env={"PATH": f"{root}/bin:/usr/bin:/bin"}, capture_output=True, text=True, timeout=30)

    def test_off_in_the_image_and_still_off_after_the_first_start(self):
        for unit in UNITS:
            with self.subTest(unit):
                root = self.image(unit)
                r = self.build(root, unit)
                self.assertEqual(r.returncode, 0, r.stderr)
                self.assertEqual(self.state(root, unit), "disabled")
                # The first start of a new installation applies the presets again.
                self.assertEqual(self.systemctl(root, "preset-all").returncode, 0)
                self.assertEqual(self.state(root, unit), "disabled")

    def test_it_can_be_turned_on_again(self):
        for unit in UNITS:
            with self.subTest(unit):
                root = self.image(unit)
                self.build(root, unit)
                self.systemctl(root, "enable", unit)
                self.assertEqual(self.state(root, unit), "enabled", "off by default, not masked")

    def test_a_unit_that_fedora_renamed_stops_the_build(self):
        for unit in UNITS:
            with self.subTest(unit):
                root = self.image(unit)
                (root / "usr/lib/systemd/system" / unit).unlink()
                self.assertNotEqual(self.build(root, unit).returncode, 0)

    def test_the_step_runs_after_the_packages_that_bring_the_unit(self):
        desktop = CONTAINERFILE.index("@kde-desktop-environment")
        for unit in UNITS:
            with self.subTest(unit):
                self.assertGreater(step(unit)[1], desktop)

    def test_cups_browsed_stays_off_also_when_fedora_starts_it(self):
        """It would add every printer that anybody on a home network announces, without a question."""
        steps = [s for s in re.findall(r"^RUN ((?:.*\\\n)*.*)$", CONTAINERFILE, re.M) if "cups.socket" in s and "is-enabled" in s]
        self.assertEqual(len(steps), 1)
        on = ["NetworkManager.service", "cups.socket", "cups.path"]
        off = ["rsyslog.service", "atd.service", "ModemManager.service", "cups.service", "cups-browsed.service"]
        for browsed in (False, True):
            with tempfile.TemporaryDirectory(prefix="nizho-quiet-") as tmp:
                root = Path(tmp)
                units = root / "usr/lib/systemd/system"
                for d in (units, root / "bin"):
                    d.mkdir(parents=True)
                (units / "multi-user.target").write_text("[Unit]\nDescription=x\n")
                for unit in on + off:
                    (units / unit).write_text("[Unit]\nDescription=x\n[Install]\nWantedBy=multi-user.target\n")
                self.systemctl(root, "enable", *on, *["cups-browsed.service"] * browsed)
                fake = root / "bin/systemctl"
                fake.write_text(f"#!/bin/sh\nexec {shutil.which('systemctl')} --root='{root}' \"$@\"\n")
                fake.chmod(0o755)
                r = subprocess.run(["sh", "-c", steps[0].replace("/usr/lib/systemd/system/", f"{units}/")], env={"PATH": f"{root}/bin:/usr/bin:/bin"}, capture_output=True, text=True, timeout=30)
                self.assertEqual(r.returncode, 0, r.stderr)
                self.assertEqual(self.state(root, "cups-browsed.service"), "disabled", f"on before: {browsed}")

    def test_the_root_key_must_come_with_the_image(self):
        root = self.image(ROOT_KEY)
        (root / "etc/unbound/dnssec-root.key").unlink()
        self.assertNotEqual(self.build(root, ROOT_KEY).returncode, 0, "nothing fetches it any more")

    def test_the_fedora_app_source_is_only_not_added_and_never_removed(self):
        # Somebody may have installed an app from it on a computer that already has it.
        self.assertNotRegex("\n".join(l for l in CONTAINERFILE.splitlines() if not l.startswith("#")), r"remote-(delete|modify)")
        for name in ("remote-delete", "remote-modify"):
            r = subprocess.run(["grep", "-rlI", name, str(Path(__file__).resolve().parent.parent / "system")], capture_output=True, text=True)
            self.assertEqual(r.stdout, "")


if __name__ == "__main__":
    unittest.main()
