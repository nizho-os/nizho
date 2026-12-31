"""The daily backup waits on a low battery. Runs the tool with a fake restic and fake power supplies.

    cd backup && python3 -m unittest test_backup_power
"""
import json
import os
import shutil
import subprocess
import sys
import tempfile
import unittest

HERE = os.path.dirname(os.path.abspath(__file__))
TOOL = os.path.join(HERE, "nizho-backup")
UNIT = os.path.join(HERE, "..", "system", "systemd", "nizho-backup.service")
WAITING = "Waiting for the charger. Battery is at 20 % or less."


class Power(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.mkdtemp(prefix="nizho-backup-power-")
        self.addCleanup(shutil.rmtree, self.tmp, True)
        self.conf = os.path.join(self.tmp, "conf", "nizho")
        self.repo = os.path.join(self.tmp, "drive")
        self.ps = os.path.join(self.tmp, "ps")
        self.log = os.path.join(self.tmp, "restic.log")
        for d in (self.conf, self.repo, self.ps):
            os.makedirs(d)
        open(os.path.join(self.repo, "config"), "w").close()
        with open(os.path.join(self.conf, "backup.json"), "w") as f:
            json.dump({"repo": self.repo, "paths": [self.tmp]}, f)
        restic = os.path.join(self.tmp, "restic")
        with open(restic, "w") as f:
            f.write('#!/bin/sh\necho "$1" >> "$RESTIC_LOG"\nexit "${RESTIC_CODE:-0}"\n')
        os.chmod(restic, 0o755)
        self.env = {"PATH": "/usr/bin:/bin", "HOME": self.tmp, "XDG_CONFIG_HOME": os.path.join(self.tmp, "conf"),
                    "NIZHO_RESTIC": restic, "NIZHO_BACKUP_PS": self.ps, "RESTIC_LOG": self.log}

    def supply(self, name, **files):
        d = os.path.join(self.ps, name)
        os.makedirs(d, exist_ok=True)
        for k, v in files.items():
            with open(os.path.join(d, k), "w") as f:
                f.write(f"{v}\n")

    def laptop(self, percent, plugged):
        self.supply("AC", type="Mains", online=int(plugged))
        self.supply("BAT0", type="Battery", capacity=percent)

    def tool(self, *args, **env):
        return subprocess.run([sys.executable, "-I", TOOL, *args], env={**self.env, **env},
                              capture_output=True, text=True, timeout=60)

    def ran(self):
        try:
            with open(self.log) as f:
                return [x for x in f.read().split() if x != "snapshots"]  # tidying also counts the copies
        except FileNotFoundError:
            return []

    def status(self):
        return json.loads(self.tool("status", "--json").stdout)

    def waiting(self):
        return os.path.exists(os.path.join(self.conf, "backup.waiting"))

    def scheduled(self):
        a = self.tool("now", "--quiet", "--scheduled")
        b = self.tool("tidy", "--scheduled")
        self.assertEqual((a.returncode, b.returncode), (0, 0), a.stderr + b.stderr)

    def test_low_on_battery_waits_and_is_not_marked_done(self):
        self.laptop(20, plugged=False)
        self.scheduled()
        self.assertEqual(self.ran(), [], "neither backup nor tidy")
        self.assertTrue(self.waiting())
        s = self.status()
        self.assertEqual((s["text"], s["last_ok"], s["waiting"]), (WAITING, None, True))

    def test_it_runs_once_charging(self):
        self.laptop(7, plugged=False)
        self.scheduled()
        self.laptop(7, plugged=True)
        self.assertNotIn("Waiting", self.status()["text"], "on the charger it is not waiting for one")
        self.scheduled()
        self.assertEqual(self.ran(), ["backup", "forget", "check"])  # the check is due once a week
        self.assertFalse(self.waiting())
        self.assertEqual(self.status()["text"], "Last backup: just now.")

    def test_a_failed_run_stays_due(self):
        self.laptop(7, plugged=False)
        self.scheduled()
        self.laptop(7, plugged=True)
        r = self.tool("now", "--quiet", "--scheduled", RESTIC_CODE="1")
        self.assertEqual(r.returncode, 1)
        self.assertTrue(self.waiting())
        self.assertIsNone(self.status()["last_ok"])

    def test_a_missing_drive_is_said_as_well(self):
        os.unlink(os.path.join(self.repo, "config"))
        self.laptop(12, plugged=False)
        self.scheduled()
        self.assertEqual(self.status()["text"], WAITING[:-1] + ". The backup drive is not connected.")
        self.laptop(12, plugged=True)
        self.scheduled()
        self.assertEqual(self.ran(), [])
        self.assertTrue(self.waiting(), "still due until a backup is saved")

    def test_a_backup_started_by_hand_always_runs(self):
        self.laptop(3, plugged=False)
        self.scheduled()
        self.assertEqual(self.tool("now").returncode, 0)
        self.assertEqual(self.ran(), ["backup"])
        self.assertFalse(self.waiting())

    def test_above_twenty_runs_on_battery(self):
        self.laptop(21, plugged=False)
        self.scheduled()
        self.assertEqual(self.ran(), ["backup", "forget", "check"])  # the check is due once a week

    def test_no_battery_no_change(self):
        self.supply("AC", type="Mains", online=0)
        self.supply("mouse", type="Battery", scope="Device", capacity=3)
        self.scheduled()
        self.assertEqual(self.ran(), ["backup", "forget", "check"])  # the check is due once a week

    def test_two_batteries_count_together(self):
        self.supply("AC", type="Mains", online=0)
        self.supply("BAT0", type="Battery", energy_now=1, energy_full=100)
        self.supply("BAT1", type="Battery", energy_now=80, energy_full=100)
        self.scheduled()
        self.assertEqual(self.ran(), ["backup", "forget", "check"])  # the check is due once a week

    def test_an_unreadable_level_does_not_hold_the_backup(self):
        self.supply("BAT0", type="Battery", capacity="?")
        self.scheduled()
        self.assertEqual(self.ran(), ["backup", "forget", "check"])  # the check is due once a week

    def test_the_timers_unit_uses_the_rule(self):
        with open(UNIT) as f:
            unit = f.read()
        self.assertIn("ExecStart=/usr/bin/nizho-backup now --quiet --scheduled\n", unit)
        self.assertIn("ExecStartPost=/usr/bin/nizho-backup tidy --scheduled\n", unit)


if __name__ == "__main__":
    unittest.main()
