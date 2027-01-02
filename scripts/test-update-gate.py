#!/usr/bin/env python3
"""Exercise nizho-update-gate with a fake power_supply tree, route table, nmcli and date.

Nothing real is queried or changed. Run: python3 -I scripts/test-update-gate.py
"""

import os
import subprocess
import tempfile
import unittest
from pathlib import Path

SCRIPT = Path(__file__).resolve().parent.parent / "system" / "nizho-update-gate"
NOW = 1_800_000_000
DAY = 86400

# Fake nmcli: prints $T/metered for the device asked about, and logs the arguments.
FAKE_NMCLI = r'''#!/bin/sh
echo "$@" >> "$NIZHO_TEST_DIR/nmcli.log"
[ -e "$NIZHO_TEST_DIR/nmcli-broken" ] && exit 1
cat "$NIZHO_TEST_DIR/metered"
'''
FAKE_DATE = r'''#!/bin/sh
echo "$NIZHO_TEST_NOW"
'''
ROUTE_HEAD = "Iface\tDestination\tGateway\tFlags\tRefCnt\tUse\tMetric\tMask\tMTU\tWindow\tIRTT\n"


class GateTest(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.dir = Path(self.tmp.name)
        for name, body in (("nmcli", FAKE_NMCLI), ("date", FAKE_DATE)):
            p = self.dir / name
            p.write_text(body)
            p.chmod(0o755)
        self.ps = self.dir / "ps"
        self.ps.mkdir()
        self.stamp = self.dir / "state" / "last-success"
        self.now = NOW
        self.route(("wlan0", 600))
        (self.dir / "metered").write_text("no (guessed)\n")

    def tearDown(self):
        self.tmp.cleanup()

    def supply(self, name, kind, online=None, **more):
        d = self.ps / name
        d.mkdir(exist_ok=True)
        (d / "type").write_text(kind + "\n")
        if online is not None:
            (d / "online").write_text(f"{online}\n")
        for key, value in more.items():
            (d / key).write_text(f"{value}\n")

    def route(self, *rows):
        lines = [ROUTE_HEAD, "lo\t0000007F\t00000000\t0001\t0\t0\t0\t000000FF\t0\t0\t0\n"]
        for dev, metric in rows:
            lines.append(f"{dev}\t00000000\t0100A8C0\t0003\t0\t0\t{metric}\t00000000\t0\t0\t0\n")
        (self.dir / "route").write_text("".join(lines))

    def age(self, seconds):
        self.stamp.parent.mkdir(exist_ok=True)
        self.stamp.write_text(f"{NOW - seconds}\n")

    def run_gate(self, arg="check"):
        env = {
            "PATH": os.environ.get("PATH", "/usr/bin:/bin"),
            "NIZHO_TEST_DIR": str(self.dir),
            "NIZHO_TEST_NOW": str(self.now),
            "NIZHO_GATE_PS": str(self.ps),
            "NIZHO_GATE_ROUTE": str(self.dir / "route"),
            "NIZHO_GATE_NMCLI": str(self.dir / "nmcli"),
            "NIZHO_GATE_DATE": str(self.dir / "date"),
            "NIZHO_GATE_STAMP": str(self.stamp),
            "NIZHO_GATE_SET_UP": str(self.dir / "set-up"),
        }
        return subprocess.run(["sh", str(SCRIPT), arg], env=env, capture_output=True, text=True)

    def test_ac_and_unmetered_runs_even_with_a_fresh_stamp(self):
        self.supply("BAT0", "Battery")
        self.supply("AC", "Mains", 1)
        self.age(10)
        self.assertEqual(self.run_gate().returncode, 0)

    def test_battery_with_fresh_stamp_skips_with_exit_1(self):
        self.supply("BAT0", "Battery")
        self.supply("AC", "Mains", 0)
        self.age(2 * DAY)
        r = self.run_gate()
        self.assertEqual(r.returncode, 1)
        self.assertIn("skipping", r.stdout)

    def test_battery_with_old_stamp_runs(self):
        self.supply("BAT0", "Battery")
        self.supply("AC", "Mains", 0)
        self.age(3 * DAY + 1)
        self.assertEqual(self.run_gate().returncode, 0)

    def test_exactly_three_days_still_skips(self):
        self.supply("BAT0", "Battery")
        self.supply("AC", "Mains", 0)
        self.age(3 * DAY)
        self.assertEqual(self.run_gate().returncode, 1)

    def test_battery_with_no_stamp_runs(self):
        self.supply("BAT0", "Battery")
        self.supply("AC", "Mains", 0)
        self.assertEqual(self.run_gate().returncode, 0)

    def test_usb_c_supply_online_counts_as_ac(self):
        self.supply("BAT0", "Battery")
        self.supply("ucsi-source-psy-0", "USB", 1)
        self.age(10)
        self.assertEqual(self.run_gate().returncode, 0)

    def test_no_battery_is_a_desktop_and_runs(self):
        self.supply("AC", "Mains", 0)
        self.age(10)
        self.assertEqual(self.run_gate().returncode, 0)

    def test_empty_power_supply_tree_runs(self):
        self.age(10)
        self.assertEqual(self.run_gate().returncode, 0)

    def test_metered_on_ac_with_fresh_stamp_skips(self):
        self.supply("BAT0", "Battery")
        self.supply("AC", "Mains", 1)
        for value in ("yes\n", "yes (guessed)\n", "guess-yes\n"):
            with self.subTest(value=value):
                (self.dir / "metered").write_text(value)
                self.age(DAY)
                self.assertEqual(self.run_gate().returncode, 1)

    def test_metered_with_old_stamp_runs(self):
        self.supply("AC", "Mains", 1)
        (self.dir / "metered").write_text("yes\n")
        for age, code in ((4 * DAY, 1), (14 * DAY, 1), (14 * DAY + 1, 0)):
            self.age(age)
            self.assertEqual(self.run_gate().returncode, code, age)

    def test_a_new_install_on_a_metered_network_waits_from_its_setup_on(self):
        self.supply("AC", "Mains", 1)
        (self.dir / "metered").write_text("yes\n")
        self.assertEqual(self.run_gate().returncode, 0, "no time to count from")
        set_up = self.dir / "set-up"
        set_up.touch()
        for age, code in ((3600, 1), (14 * DAY, 1), (14 * DAY + 1, 0)):
            os.utime(set_up, (NOW - age, NOW - age))
            self.assertEqual(self.run_gate().returncode, code, age)
        # The clock was years behind or ahead at the setup: that never holds updates back.
        for wrong in (0, NOW + 1, NOW + 4000 * DAY):
            os.utime(set_up, (wrong, wrong))
            self.assertEqual(self.run_gate().returncode, 0, wrong)
        # After the first download only that one counts, and an odd note counts as none.
        os.utime(set_up, (NOW - 3600, NOW - 3600))
        self.age(14 * DAY + 1)
        self.assertEqual(self.run_gate().returncode, 0)
        self.stamp.write_text("hello\n")
        self.assertEqual(self.run_gate().returncode, 0)
        self.stamp.unlink()
        (self.dir / "metered").write_text("no\n")
        self.assertEqual(self.run_gate().returncode, 0, "not metered")

    def test_a_low_battery_skips_however_old_the_last_download_is(self):
        self.supply("AC", "Mains", 0)
        for level, code in ((5, 1), (39, 1), (40, 0), (100, 0)):
            self.supply("BAT0", "Battery", capacity=level)
            for age in (4 * DAY, 400 * DAY):
                self.age(age)
                done = self.run_gate()
                self.assertEqual(done.returncode, code, (level, age))
                self.assertEqual("below 40 %" in done.stdout, code == 1)
        self.supply("BAT0", "Battery", capacity=5)
        self.stamp.unlink()
        self.assertEqual(self.run_gate().returncode, 1, "no download yet")
        self.supply("AC", "Mains", 1)
        self.assertEqual(self.run_gate().returncode, 0, "the charger is in")

    def test_a_level_that_cannot_be_read_does_not_block(self):
        self.supply("AC", "Mains", 0)
        self.age(4 * DAY)
        for level in ("", "-1", "low", "99999999999999999999"):
            self.supply("BAT0", "Battery", capacity=level)
            self.assertEqual(self.run_gate().returncode, 0, level)

    def test_two_batteries_count_together(self):
        self.supply("AC", "Mains", 0)
        self.age(4 * DAY)
        for first, second, code in ((5, 90, 0), (45, 5, 1)):
            self.supply("BAT0", "Battery", capacity=first)
            self.supply("BAT1", "Battery", capacity=second)
            self.assertEqual(self.run_gate().returncode, code, (first, second))

    def test_the_battery_of_a_mouse_is_not_the_one_of_the_computer(self):
        self.supply("hidpp_battery_0", "Battery", scope="Device", capacity=10)
        self.age(10)
        self.assertEqual(self.run_gate().returncode, 0, "a desktop")
        self.supply("BAT0", "Battery", capacity=80)
        self.supply("AC", "Mains", 0)
        self.age(4 * DAY)
        self.assertEqual(self.run_gate().returncode, 0, "a laptop at 80 %")

    def test_the_gate_looks_after_a_meeting_and_a_click_never_asks_it(self):
        root = SCRIPT.parent
        unit = (root / "systemd/bootc-fetch-apply-updates.service.d/20-nizho-update-gate.conf").read_text()
        self.assertEqual([l for l in unit.splitlines() if l.startswith("ExecCondition")],
                         ["ExecCondition=+/usr/libexec/nizho-meeting-wait --hours 6", "ExecCondition=+/usr/libexec/nizho-update-gate check"])
        self.assertNotIn("update-gate", (root / "nizho-upgrade").read_text())

    def test_the_download_starts_after_tuned_has_started(self):
        """tuned 2.29 runs `bootc loader-entries set-options-for-source --source tuned` before it takes its bus name. bootc
        waits there for the lock of a download, and systemd ends tuned after 90 s: no power profiles until the next start."""
        unit = (SCRIPT.parent / "systemd/bootc-fetch-apply-updates.service.d/20-nizho-update-gate.conf").read_text()
        lines = [l for l in unit.splitlines() if l and not l.startswith("#")]
        self.assertEqual(lines[:2], ["[Unit]", "After=tuned.service"])
        self.assertEqual(lines[2], "[Service]")
        self.assertNotRegex(unit, r"(?m)^(Requires|Wants|BindsTo|PartOf)=", "ordering only: a computer without tuned still updates")

    def test_the_words_name_the_numbers_of_the_gate(self):
        script = SCRIPT.read_text()
        self.assertIn(f"BATTERY_AGE={3 * DAY} ", script)
        self.assertIn(f"METERED_AGE={14 * DAY} ", script)
        self.assertIn("LEAST_CHARGE=40 ", script)
        setup = script.split("NIZHO_GATE_SET_UP:-")[1].split("}")[0]
        self.assertIn(f"touch {setup}\n", (SCRIPT.parent / "nizho-oobe-apply").read_text())
        root = SCRIPT.parent.parent
        self.assertIn("below 40% battery, up to 3 days on battery and up to 14 days on a metered network. Download update in the Updates app gets it now.",
                      (root / "nizho-shell/nizho-settings/src/more.rs").read_text())
        for name in ("PERFORMANCE.md", "CONTACTS.md"):
            text = " ".join((root / "docs" / name).read_text().split())
            for words in ("below 40 % charge", "under 3 days old", "under 14 days old"):
                self.assertIn(words, text, name)

    def test_unknown_and_unmetered_values_run(self):
        self.supply("AC", "Mains", 1)
        self.age(10)
        for value in ("unknown\n", "no\n", "no (guessed)\n", "\n"):
            with self.subTest(value=value):
                (self.dir / "metered").write_text(value)
                self.assertEqual(self.run_gate().returncode, 0)

    def test_asks_nmcli_about_the_lowest_metric_default_route(self):
        self.supply("AC", "Mains", 1)
        self.route(("wlan0", 600), ("enp3s0", 100))
        self.age(10)
        self.run_gate()
        self.assertEqual((self.dir / "nmcli.log").read_text().strip(), "-t -g GENERAL.METERED dev show enp3s0")

    def test_no_default_route_runs_without_asking_nmcli(self):
        self.supply("AC", "Mains", 1)
        self.route()
        self.age(10)
        self.assertEqual(self.run_gate().returncode, 0)
        self.assertFalse((self.dir / "nmcli.log").exists())

    def test_nmcli_failure_runs(self):
        self.supply("AC", "Mains", 1)
        (self.dir / "nmcli-broken").write_text("")
        self.age(10)
        self.assertEqual(self.run_gate().returncode, 0)

    def test_garbage_or_future_stamp_counts_as_stale(self):
        self.supply("BAT0", "Battery")
        self.supply("AC", "Mains", 0)
        self.stamp.parent.mkdir()
        for content in ("hello\n", "", f"{NOW + 1000}\n"):
            with self.subTest(content=content):
                self.stamp.write_text(content)
                self.assertEqual(self.run_gate().returncode, 0)

    def test_stamp_writes_the_current_time_and_creates_the_folder(self):
        r = self.run_gate("stamp")
        self.assertEqual(r.returncode, 0)
        self.assertEqual(self.stamp.read_text().strip(), str(NOW))
        self.assertFalse(self.stamp.with_name("last-success.new").exists())

    def test_check_after_stamp_on_battery_skips(self):
        self.supply("BAT0", "Battery")
        self.supply("AC", "Mains", 0)
        self.run_gate("stamp")
        self.assertEqual(self.run_gate().returncode, 1)
        self.now = NOW + 3 * DAY + 5
        self.assertEqual(self.run_gate().returncode, 0)

    def test_a_download_that_could_not_be_started_is_told_until_one_starts(self):
        file = self.dir / "run" / "update-not-started"
        def ended(result, status=""):
            done = subprocess.run(["sh", str(SCRIPT), "ended"], capture_output=True, text=True, env={
                "PATH": "/usr/bin:/bin", "NIZHO_GATE_NOT_STARTED": str(file), "SERVICE_RESULT": result, "EXIT_STATUS": status})
            self.assertEqual(done.returncode, 0, done.stderr)
            return done.stderr
        for status in ("203", "229"):
            self.assertIn(f"could not be started (systemd status {status})", ended("exit-code", status))
            self.assertIn("press Download update here", file.read_text())
            self.assertEqual(file.stat().st_mode & 0o777, 0o644)
            self.assertEqual(ended("exec-condition"), "")
            self.assertTrue(file.exists(), "a skipped run shows nothing new")
            self.assertEqual(ended(*{"203": ("exit-code", "1"), "229": ("success", "0")}[status]), "")
            self.assertFalse(file.exists())
        self.assertEqual([p.name for p in file.parent.iterdir()], [])

    def test_a_refused_context_can_only_stop_the_download_itself(self):
        """systemd takes any other end of ExecCondition than 0 and 255 for a clean skip, also 203: could not be executed."""
        lines = (SCRIPT.parent / "systemd/bootc-fetch-apply-updates.service.d/20-nizho-update-gate.conf").read_text().splitlines()
        first = [l for l in lines if l.startswith(("ExecCondition=", "ExecStartPre=", "ExecStopPost="))]
        self.assertIn("ExecCondition=+/usr/libexec/nizho-update-gate check", first)
        self.assertIn("ExecStopPost=+/usr/libexec/nizho-update-gate ended", first)
        self.assertEqual([l for l in first if "=+" not in l], [])

    def test_unknown_argument_is_a_usage_error(self):
        self.assertEqual(self.run_gate("bogus").returncode, 2)


if __name__ == "__main__":
    unittest.main()
