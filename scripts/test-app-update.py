#!/usr/bin/env python3
"""Exercise system/nizho-app-update with fake nmcli, flatpak and power_supply files.

Nothing real is queried or changed. Run: python3 -I scripts/test-app-update.py
"""

import os
import re
import subprocess
import tempfile
import unittest
from pathlib import Path

SYSTEM = Path(__file__).resolve().parent.parent / "system"
SCRIPT = SYSTEM / "nizho-app-update"
PERMS = SYSTEM / "nizho-app-update-perms"

# Fake nmcli: metered state and connectivity come from files in $T.
FAKE_NMCLI = r'''#!/bin/sh
case "$*" in
*GENERAL.METERED*) cat "$T/metered" ;;
*CONNECTIVITY*) cat "$T/connectivity" ;;
esac
'''
# Fake flatpak. `list` prints before.tsv until `update` ran, then after.tsv. `remotes` prints remotes.txt
# (default: flathub). `remote-ls` prints updates.tsv (application, ref, origin, options), or updates-REMOTE.tsv
# when that file exists; like the real one (1.18.1) it fails as a whole when one of the sources it has to ask
# is dead (a file dead-REMOTE): asked without a name that is any source, asked with a name only that one.
# `update` fails when one of the refs it was given is listed in update-fails-refs. Like the real one it hides rows that have options (end of life)
# unless --all is given, and prints the options column only when it is asked for. `info` and `remote-info` print installed/<id> and
# incoming/<id> (a missing file is an unreadable side).
FAKE_FLATPAK = r"""#!/bin/sh
echo "$@" >> "$T/flatpak.log"
case "$1" in
list) if [ -e "$T/updated" ]; then cat "$T/after.tsv"; else cat "$T/before.tsv"; fi ;;
remotes) if [ -e "$T/remotes.txt" ]; then cat "$T/remotes.txt"; else echo flathub; fi ;;
remote-ls) [ -e "$T/remote-ls-fails" ] && exit 1
    for last; do :; done
    case "$last" in
    -*) ls "$T"/dead-* > /dev/null 2>&1 && exit 1; f="$T/updates.tsv" ;;
    *) [ -e "$T/dead-$last" ] && exit 1
        f="$T/updates-$last.tsv"; [ -e "$f" ] || f="$T/updates.tsv" ;;
    esac
    case "$*" in *--all*) cat "$f" ;; *) awk -F'\t' 'NF < 4 || $4 == ""' "$f" ;; esac ;;
info) cat "$T/installed/$4" ;;
remote-info) ref=$5; id=${ref#*/}; id=${id%%/*}; cat "$T/incoming/$id" ;;
update) [ -e "$T/update-fails" ] && exit 1
    if [ -e "$T/update-fails-refs" ]; then for a; do grep -qxF -- "$a" "$T/update-fails-refs" && exit 1; done; fi
    touch "$T/updated" ;;
esac
"""
META = "[Application]\nname={id}\n\n[Context]\nsockets=wayland;\nfilesystems=xdg-download;\n"


class AppUpdateTest(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.t = Path(self.tmp.name)
        bindir = self.t / "bin"
        bindir.mkdir()
        for name, body in (("nmcli", FAKE_NMCLI), ("flatpak", FAKE_FLATPAK)):
            p = bindir / name
            p.write_text(body)
            p.chmod(0o755)
        self.ps = self.t / "ps"
        self.ps.mkdir()
        self.conf = self.t / "cfg" / "app-update.conf"
        self.state = self.t / "state" / "nizho" / "app-update"
        (self.t / "metered").write_text("GENERAL.METERED:no (guessed)\nGENERAL.METERED:unknown\n")
        (self.t / "connectivity").write_text("full\n")
        (self.t / "installed").mkdir()
        (self.t / "incoming").mkdir()
        self.pending("org.mozilla.firefox", "org.videolan.VLC")
        self.apps("org.mozilla.firefox\tc1\tFirefox\norg.videolan.VLC\tv1\tVLC\n")
        self.after("org.mozilla.firefox\tc1\tFirefox\norg.videolan.VLC\tv1\tVLC\n")
        self.supply("AC", "Mains", 1)

    def tearDown(self):
        self.tmp.cleanup()

    def pending(self, *ids, same=True, options=None):
        rows = ""
        for i in ids:
            rows += f"{i}\tapp/{i}/x86_64/stable\tflathub\t{(options or {}).get(i, '')}\n"
            (self.t / "installed" / i).write_text(META.format(id=i))
            if same:
                (self.t / "incoming" / i).write_text(META.format(id=i))
        (self.t / "updates.tsv").write_text(rows)

    def apps(self, tsv):
        (self.t / "before.tsv").write_text(tsv)

    def after(self, tsv):
        (self.t / "after.tsv").write_text(tsv)

    def supply(self, name, kind, online=None):
        d = self.ps / name
        d.mkdir(exist_ok=True)
        (d / "type").write_text(kind + "\n")
        if online is not None:
            (d / "online").write_text(f"{online}\n")

    def run_script(self, today=None):
        env = {
            "PATH": f"{self.t / 'bin'}:/usr/bin:/bin",
            "T": str(self.t),
            "NIZHO_AU_CONF": str(self.conf),
            "NIZHO_AU_STATE": str(self.state),
            "NIZHO_AU_PS": str(self.ps),
            "NIZHO_AU_PERMS": str(PERMS),
        }
        # Without a day, each call is a new day: the script runs once a day (see OncePerDayTest).
        self.days = getattr(self, "days", 0) + 1
        env["NIZHO_AU_TODAY"] = today or f"2027-01-{self.days:02}"
        return subprocess.run([str(SCRIPT)], env=env, capture_output=True, text=True)

    def record(self):
        return dict(l.split("=", 1) for l in self.state.read_text().splitlines())

    def flatpak_updated(self):
        log = (self.t / "flatpak.log")
        return log.exists() and "update --user --noninteractive -y" in log.read_text()

    def test_updates_and_names_apps(self):
        self.after("org.mozilla.firefox\tc2\tFirefox\norg.videolan.VLC\tv2\tVLC\n")
        r = self.run_script()
        self.assertEqual(r.returncode, 0, r.stderr)
        self.assertTrue(self.flatpak_updated())
        self.assertEqual(self.record()["result"], "updated")
        self.assertEqual(self.record()["count"], "2")
        self.assertEqual(self.record()["apps"], "Firefox,VLC")

    def test_only_changed_apps_are_named(self):
        self.after("org.mozilla.firefox\tc1\tFirefox\norg.videolan.VLC\tv2\tVLC\n")
        self.run_script()
        self.assertEqual(self.record()["apps"], "VLC")
        self.assertEqual(self.record()["count"], "1")

    def test_nothing_to_update(self):
        (self.t / "updates.tsv").write_text("")
        r = self.run_script()
        self.assertEqual(r.returncode, 0)
        self.assertEqual(self.record()["result"], "nothing")
        self.assertEqual(self.record()["count"], "0")
        self.assertEqual(self.record()["apps"], "")

    def test_setting_off_does_nothing_and_writes_nothing(self):
        self.conf.parent.mkdir()
        self.conf.write_text("auto=off\n")
        r = self.run_script()
        self.assertEqual(r.returncode, 0)
        self.assertFalse(self.flatpak_updated())
        self.assertFalse(self.state.exists())

    def test_setting_on_runs(self):
        self.conf.parent.mkdir()
        self.conf.write_text("auto=on\n")
        self.run_script()
        self.assertTrue(self.flatpak_updated())

    def test_battery_skips(self):
        self.supply("AC", "Mains", 0)
        self.supply("BAT0", "Battery")
        r = self.run_script()
        self.assertEqual(r.returncode, 0)
        self.assertFalse(self.flatpak_updated())
        self.assertEqual(self.record()["result"], "battery")

    def test_battery_with_mains_online_runs(self):
        self.supply("BAT0", "Battery")
        self.run_script()
        self.assertTrue(self.flatpak_updated())

    def test_no_battery_at_all_runs(self):
        for d in self.ps.iterdir():
            (d / "type").unlink()
        self.run_script()
        self.assertTrue(self.flatpak_updated())

    def test_device_scope_supply_is_not_the_computers_battery(self):
        # A wireless mouse reports a battery with scope Device; with no mains supply and no real
        # battery this is a desktop PC, which must still update.
        self.supply("hidpp_battery_0", "Battery")
        (self.ps / "hidpp_battery_0" / "scope").write_text("Device\n")
        (self.ps / "AC" / "type").unlink()
        r = self.run_script()
        self.assertEqual(r.returncode, 0, r.stderr)
        self.assertTrue(self.flatpak_updated())
        self.assertNotEqual(self.record()["result"], "battery")

    def test_system_scope_battery_still_counts(self):
        self.supply("AC", "Mains", 0)
        self.supply("BAT0", "Battery")
        (self.ps / "BAT0" / "scope").write_text("System\n")
        self.supply("mouse", "Battery")
        (self.ps / "mouse" / "scope").write_text("Device\n")
        self.run_script()
        self.assertFalse(self.flatpak_updated())
        self.assertEqual(self.record()["result"], "battery")

    def test_eol_rebase_app_is_held_and_never_passed_to_update(self):
        for opts in ("eol-rebase=org.new.App", "eol=Replaced,eol-rebase=org.new.App", "eol=unmaintained"):
            with self.subTest(options=opts):
                (self.t / "flatpak.log").unlink(missing_ok=True)
                (self.t / "updated").unlink(missing_ok=True)
                self.pending("org.mozilla.firefox", "org.videolan.VLC", options={"org.videolan.VLC": opts})
                self.after("org.mozilla.firefox\tc2\tFirefox\norg.videolan.VLC\tv1\tVLC\n")
                self.run_script()
                log = (self.t / "flatpak.log").read_text()
                self.assertIn("remote-ls --user --updates --all --columns=application,ref,origin,options", log)
                self.assertIn("update --user --noninteractive -y app/org.mozilla.firefox/x86_64/stable", log)
                self.assertNotIn("org.videolan.VLC/x86_64", log.split("update --user")[1])
                rec = self.record()
                self.assertEqual((rec["result"], rec["count"], rec["held"]), ("updated+held", "1", "1"))
                self.assertEqual(rec["held_apps"], "VLC")

    def test_only_eol_apps_waiting_gives_held_and_no_update_call(self):
        self.pending("org.videolan.VLC", options={"org.videolan.VLC": "eol-rebase=org.new.App"})
        self.run_script()
        self.assertNotIn("update --user", (self.t / "flatpak.log").read_text())
        self.assertEqual(self.record()["result"], "held")

    def test_eol_runtime_is_left_out_of_the_update_list(self):
        (self.t / "updates.tsv").write_text(
            "org.freedesktop.Platform\truntime/org.freedesktop.Platform/x86_64/22.08\tflathub\teol=Unsupported\n"
            "org.gnome.Platform\truntime/org.gnome.Platform/x86_64/47\tflathub\t\n")
        self.run_script()
        log = (self.t / "flatpak.log").read_text()
        self.assertIn("-y runtime/org.gnome.Platform/x86_64/47", log)
        self.assertNotIn("22.08", log.split("update --user")[1])

    def test_forged_rows_in_eol_text_update_nothing(self):
        # A publisher's end-of-life text with a newline and tabs makes a fake row for another ref.
        forged = ("org.mozilla.firefox\tapp/org.mozilla.firefox/x86_64/stable\tflathub\teol=x\n"
                  "org.evil.App\tapp/org.evil.App/x86_64/stable\tflathub\t\n")
        for rows in (
            forged,
            "org.mozilla.firefox\tapp/org.mozilla.firefox/x86_64/stable\tflathub\teol=x\n\t\tapp/org.mozilla.firefox/x86_64/stable\t\n",
            "org.mozilla.firefox\tapp/org.mozilla.firefox/x86_64/stable\tflathub\t\n"
            "org.mozilla.firefox\tapp/org.mozilla.firefox/x86_64/stable\tflathub\teol=x\n",
            "org.mozilla.firefox\tapp/org.mozilla.firefox/x86_64/beta\tflathub\t\n"
            "org.mozilla.firefox\tapp/org.mozilla.firefox/x86_64/stable\tflathub\t\n",
        ):
            with self.subTest(rows=rows):
                (self.t / "flatpak.log").unlink(missing_ok=True)
                (self.t / "updates.tsv").write_text(rows)
                r = self.run_script()
                self.assertEqual(r.returncode, 1)
                self.assertEqual(self.record()["result"], "failed")
                self.assertNotIn("update --user", (self.t / "flatpak.log").read_text())

    def test_names_that_break_flatpaks_rules_update_nothing(self):
        good = "org.mozilla.firefox\tapp/org.mozilla.firefox/x86_64/stable\tflathub\t\n"
        bad_rows = {
            "id with space": "org.evil App\tapp/org.evil App/x86_64/stable\tflathub\t\n",
            "one dot": "org.App\tapp/org.App/x86_64/stable\tflathub\t\n",
            "segment starts with digit": "org.1evil.App\tapp/org.1evil.App/x86_64/stable\tflathub\t\n",
            "dash in a middle segment": "org.e-vil.App\tapp/org.e-vil.App/x86_64/stable\tflathub\t\n",
            "id differs from ref": "org.mozilla.firefox\tapp/org.videolan.VLC/x86_64/stable\tflathub\t\n",
            "bad arch": "org.mozilla.firefox\tapp/org.mozilla.firefox/x86-64/stable\tflathub\t\n",
            "bad branch": "org.mozilla.firefox\tapp/org.mozilla.firefox/x86_64/.stable\tflathub\t\n",
            "extra path part": "org.mozilla.firefox\tapp/org.mozilla.firefox/x86_64/stable/x\tflathub\t\n",
            "bad kind": "org.mozilla.firefox\tapps/org.mozilla.firefox/x86_64/stable\tflathub\t\n",
            "bad remote": "org.mozilla.firefox\tapp/org.mozilla.firefox/x86_64/stable\t-flathub\t\n",
            "not installed": "org.evil.App\tapp/org.evil.App/x86_64/stable\tflathub\t\n",
            "ref without id": "\tapp/org.mozilla.firefox/x86_64/stable\tflathub\t\n",
            "id without ref": "org.mozilla.firefox\n",
        }
        for name, row in bad_rows.items():
            with self.subTest(case=name):
                (self.t / "flatpak.log").unlink(missing_ok=True)
                (self.t / "updates.tsv").write_text(good + row)
                r = self.run_script()
                self.assertEqual(r.returncode, 1)
                self.assertEqual(self.record()["result"], "failed")
                self.assertNotIn("update --user", (self.t / "flatpak.log").read_text())

    def test_metered_skips(self):
        for value in ("yes", "guess-yes", "yes (guessed)"):
            with self.subTest(value=value):
                (self.t / "flatpak.log").unlink(missing_ok=True)
                (self.t / "metered").write_text(f"GENERAL.METERED:{value}\n")
                self.run_script()
                self.assertFalse(self.flatpak_updated())
                self.assertEqual(self.record()["result"], "metered")

    def test_unmetered_values_run(self):
        for value in ("no", "no (guessed)", "unknown"):
            with self.subTest(value=value):
                (self.t / "flatpak.log").unlink(missing_ok=True)
                (self.t / "updated").unlink(missing_ok=True)
                (self.t / "metered").write_text(f"GENERAL.METERED:{value}\n")
                self.run_script()
                self.assertTrue(self.flatpak_updated())

    def test_no_network_skips(self):
        (self.t / "connectivity").write_text("none\n")
        self.run_script()
        self.assertFalse(self.flatpak_updated())
        self.assertEqual(self.record()["result"], "offline")

    def test_failure_is_recorded_and_exits_nonzero(self):
        (self.t / "update-fails").write_text("")
        r = self.run_script()
        self.assertEqual(r.returncode, 1)
        self.assertEqual(self.record()["result"], "failed")
        self.assertEqual(self.record()["count"], "0")

    def test_state_file_holds_only_time_result_count_and_names(self):
        # A hostile app name: control characters, a comma, an equals sign, an extra line.
        self.after("org.mozilla.firefox\tc2\tFire,fox\x01=x\nsecret=1\norg.videolan.VLC\tv2\tVLC\n")
        self.run_script()
        lines = self.state.read_text().splitlines()
        self.assertEqual([l.split("=", 1)[0] for l in lines],
                         ["time", "result", "count", "held", "apps", "held_apps", "no_list", "update_failed"])
        rec = self.record()
        self.assertRegex(rec["time"], r"^\d{10}$")
        self.assertRegex(rec["count"], r"^\d+$")
        self.assertIn(rec["result"], {"updated", "held", "updated+held", "nothing", "battery", "metered", "offline", "failed"})
        self.assertNotIn("\x01", rec["apps"])
        self.assertEqual(len(rec["apps"].split(",")), int(rec["count"]))

    def test_state_has_no_paths_hosts_or_accounts(self):
        self.after("org.mozilla.firefox\tc2\tFirefox\n")
        self.run_script()
        text = self.state.read_text()
        self.assertNotIn(str(self.t), text)
        self.assertNotIn("/", text)
        self.assertNotIn("@", text)

    def test_setting_off_never_asks_flatpak_anything(self):
        self.conf.parent.mkdir()
        self.conf.write_text("auto=off\n")
        self.run_script()
        self.assertFalse((self.t / "flatpak.log").exists())

    def test_app_asking_for_more_is_held_and_not_updated(self):
        (self.t / "incoming" / "org.videolan.VLC").write_text(
            META.format(id="x").replace("filesystems=xdg-download;", "filesystems=xdg-download;home;"))
        self.after("org.mozilla.firefox\tc2\tFirefox\norg.videolan.VLC\tv1\tVLC\n")
        r = self.run_script()
        self.assertEqual(r.returncode, 0, r.stderr)
        log = (self.t / "flatpak.log").read_text()
        self.assertIn("app/org.mozilla.firefox/x86_64/stable", log)
        self.assertNotIn("update --user --noninteractive -y app/org.videolan.VLC", log)
        rec = self.record()
        self.assertEqual((rec["result"], rec["count"], rec["held"]), ("updated+held", "1", "1"))
        self.assertEqual((rec["apps"], rec["held_apps"]), ("Firefox", "VLC"))

    def test_only_held_apps_gives_result_held_and_no_update_call(self):
        self.pending("org.videolan.VLC", same=False)
        (self.t / "incoming" / "org.videolan.VLC").write_text(
            META.format(id="x").replace("sockets=wayland;", "sockets=wayland;pcsc;"))
        self.run_script()
        self.assertNotIn("update --user", (self.t / "flatpak.log").read_text())
        rec = self.record()
        self.assertEqual((rec["result"], rec["count"], rec["held"]), ("held", "0", "1"))
        self.assertEqual(rec["held_apps"], "VLC")

    def test_unreadable_metadata_holds_the_app(self):
        (self.t / "incoming" / "org.videolan.VLC").unlink()
        self.run_script()
        rec = self.record()
        self.assertEqual(rec["held_apps"], "VLC")
        self.assertEqual(rec["held"], "1")
        (self.t / "flatpak.log").unlink()
        (self.t / "incoming" / "org.videolan.VLC").write_text(META.format(id="x"))
        (self.t / "installed" / "org.videolan.VLC").unlink()
        self.run_script()
        self.assertEqual(self.record()["held_apps"], "VLC")

    def test_runtime_updates_without_a_permission_check(self):
        (self.t / "updates.tsv").write_text(
            "org.freedesktop.Platform\truntime/org.freedesktop.Platform/x86_64/24.08\tflathub\n")
        self.run_script()
        log = (self.t / "flatpak.log").read_text()
        self.assertIn("update --user --noninteractive -y runtime/org.freedesktop.Platform/x86_64/24.08", log)
        self.assertNotIn("info", log)

    def test_listing_failure_is_failed(self):
        (self.t / "remote-ls-fails").write_text("")
        r = self.run_script()
        self.assertEqual(r.returncode, 1)
        self.assertEqual(self.record()["result"], "failed")
        self.assertNotIn("update --user", (self.t / "flatpak.log").read_text())


class SourcesTest(AppUpdateTest):
    """Each Flatpak source is asked and updated on its own (BUGS B7: one dead remote stopped every update)."""

    def two_sources(self):
        (self.t / "remotes.txt").write_text("flathub\nbeta\n")
        (self.t / "updates-flathub.tsv").write_text(
            "org.mozilla.firefox\tapp/org.mozilla.firefox/x86_64/stable\tflathub\t\n")
        (self.t / "updates-beta.tsv").write_text("org.videolan.VLC\tapp/org.videolan.VLC/x86_64/stable\tbeta\t\n")
        self.after("org.mozilla.firefox\tc2\tFirefox\norg.videolan.VLC\tv1\tVLC\n")

    def log(self):
        return (self.t / "flatpak.log").read_text()

    def test_a_dead_source_does_not_stop_the_others(self):
        self.two_sources()
        (self.t / "dead-beta").write_text("")
        r = self.run_script()
        rec = self.record()
        self.assertEqual(rec["result"], "updated")
        self.assertEqual(rec["apps"], "Firefox")
        self.assertEqual(rec["no_list"], "beta")
        self.assertEqual(rec["update_failed"], "")
        self.assertIn("update --user --noninteractive -y app/org.mozilla.firefox/x86_64/stable", self.log())
        self.assertNotIn("VLC/x86_64", self.log().split("update --user")[1])
        self.assertEqual(r.returncode, 1)
        self.assertIn("no update list from beta", r.stderr)

    def test_dead_source_with_nothing_else_waiting_is_named(self):
        self.two_sources()
        (self.t / "updates-flathub.tsv").write_text("")
        (self.t / "dead-beta").write_text("")
        r = self.run_script()
        self.assertEqual(self.record()["result"], "nothing")
        self.assertEqual(self.record()["no_list"], "beta")
        self.assertEqual(r.returncode, 1)

    def test_every_source_dead_is_failed_and_names_them(self):
        self.two_sources()
        (self.t / "dead-beta").write_text("")
        (self.t / "dead-flathub").write_text("")
        r = self.run_script()
        self.assertEqual(r.returncode, 1)
        self.assertEqual(self.record()["result"], "failed")
        self.assertEqual(self.record()["no_list"], "beta,flathub")
        self.assertNotIn("update --user", self.log())

    def test_each_source_is_updated_in_its_own_call(self):
        self.two_sources()
        self.after("org.mozilla.firefox\tc2\tFirefox\norg.videolan.VLC\tv2\tVLC\n")
        r = self.run_script()
        self.assertEqual(r.returncode, 0, r.stderr)
        updates = [l for l in self.log().splitlines() if l.startswith("update ")]
        self.assertEqual(sorted(updates), ["update --user --noninteractive -y app/org.mozilla.firefox/x86_64/stable",
                                           "update --user --noninteractive -y app/org.videolan.VLC/x86_64/stable"])
        self.assertEqual(self.record()["apps"], "Firefox,VLC")
        self.assertEqual(self.record()["no_list"], "")

    def test_a_failed_update_of_one_source_keeps_the_others(self):
        self.two_sources()
        (self.t / "update-fails-refs").write_text("app/org.videolan.VLC/x86_64/stable\n")
        r = self.run_script()
        self.assertEqual(r.returncode, 1)
        rec = self.record()
        self.assertEqual((rec["result"], rec["apps"], rec["update_failed"]), ("updated", "Firefox", "beta"))
        self.assertIn("the update from beta failed", r.stderr)

    def test_row_naming_another_source_updates_nothing(self):
        self.two_sources()
        (self.t / "updates-beta.tsv").write_text(
            "org.videolan.VLC\tapp/org.videolan.VLC/x86_64/stable\tflathub\t\n")
        r = self.run_script()
        self.assertEqual(r.returncode, 1)
        self.assertEqual(self.record()["result"], "failed")
        self.assertNotIn("update --user", self.log())

    def test_odd_source_names_are_not_asked_or_recorded(self):
        (self.t / "remotes.txt").write_text("flathub\n-o evil\na/b\n$(touch x)\n\n")
        self.after("org.mozilla.firefox\tc2\tFirefox\norg.videolan.VLC\tv2\tVLC\n")
        r = self.run_script()
        self.assertEqual(r.returncode, 0, r.stderr)
        asked = [l for l in self.log().splitlines() if l.startswith("remote-ls")]
        self.assertEqual(len(asked), 1)
        self.assertTrue(asked[0].endswith(" flathub"))

    def test_no_sources_at_all_is_nothing(self):
        (self.t / "remotes.txt").write_text("")
        r = self.run_script()
        self.assertEqual(r.returncode, 0)
        self.assertEqual(self.record()["result"], "nothing")


class OncePerDayTest(AppUpdateTest):
    """The timer starts the script every hour; a day mark keeps it to one finished run a day (BUGS B8)."""

    def asked(self):
        log = self.t / "flatpak.log"
        return log.read_text().count("remote-ls") if log.exists() else 0

    def mark(self):
        return dict(l.split("=", 1) for l in Path(str(self.state) + ".day").read_text().splitlines())

    def test_a_finished_run_is_not_repeated_the_same_day(self):
        self.run_script("2026-12-30")
        self.assertEqual(self.asked(), 1)
        self.assertEqual(self.mark(), {"day": "2026-12-30", "done": "1", "fails": "0"})
        first = self.state.read_text()
        r = self.run_script("2026-12-30")
        self.assertEqual(r.returncode, 0)
        self.assertEqual(self.asked(), 1)
        self.assertEqual(self.state.read_text(), first)

    def test_the_next_day_runs_again(self):
        self.run_script("2026-12-30")
        self.run_script("2026-12-31")
        self.assertEqual(self.asked(), 2)
        self.assertEqual(self.mark()["day"], "2026-12-31")

    def test_a_run_skipped_on_battery_is_tried_again_the_same_day(self):
        self.supply("AC", "Mains", 0)
        self.supply("BAT0", "Battery")
        self.run_script("2026-12-30")
        self.assertEqual(self.record()["result"], "battery")
        self.assertFalse(Path(str(self.state) + ".day").exists())
        self.supply("AC", "Mains", 1)
        self.run_script("2026-12-30")
        self.assertEqual(self.asked(), 1)
        self.assertEqual(self.record()["result"], "nothing")
        self.assertEqual(self.mark()["done"], "1")

    def test_offline_and_metered_runs_are_tried_again(self):
        (self.t / "connectivity").write_text("none\n")
        self.run_script("2026-12-30")
        (self.t / "connectivity").write_text("full\n")
        (self.t / "metered").write_text("GENERAL.METERED:yes\n")
        self.run_script("2026-12-30")
        self.assertEqual(self.record()["result"], "metered")
        self.assertEqual(self.asked(), 0)
        (self.t / "metered").write_text("GENERAL.METERED:no\n")
        self.run_script("2026-12-30")
        self.assertEqual(self.asked(), 1)

    def test_a_failed_run_is_tried_again_but_not_all_day(self):
        (self.t / "dead-flathub").write_text("")
        for n in range(1, 9):
            r = self.run_script("2026-12-30")
            self.assertEqual(self.asked(), min(n, 6))
            self.assertEqual(r.returncode, 1 if n <= 6 else 0)
        self.assertEqual(self.mark(), {"day": "2026-12-30", "done": "0", "fails": "6"})
        (self.t / "dead-flathub").unlink()
        self.run_script("2026-12-31")
        self.assertEqual(self.mark(), {"day": "2026-12-31", "done": "1", "fails": "0"})

    def test_a_failed_run_then_a_good_one_marks_the_day_done(self):
        (self.t / "dead-flathub").write_text("")
        self.run_script("2026-12-30")
        (self.t / "dead-flathub").unlink()
        self.run_script("2026-12-30")
        self.assertEqual(self.mark()["done"], "1")
        self.run_script("2026-12-30")
        self.assertEqual(self.asked(), 2)

    def test_a_run_stopped_by_a_signal_is_not_counted(self):
        """A shutdown in the middle of a run is no failure: with bash the EXIT trap counted it as one."""
        flatpak = self.t / "bin" / "flatpak"
        flatpak.write_text("#!/bin/sh\n[ \"$1\" = remote-ls ] && { kill -TERM $(cat \"$T/pid\"); exit 1; }\n"
                           + flatpak.read_text())
        script = self.t / "started"
        script.write_text(f"echo $$ > {self.t}/pid\n" + SCRIPT.read_text())
        env = {"PATH": f"{self.t / 'bin'}:/usr/bin:/bin", "T": str(self.t), "TMPDIR": str(self.t / "tmp"),
               "NIZHO_AU_CONF": str(self.conf), "NIZHO_AU_STATE": str(self.state), "NIZHO_AU_PS": str(self.ps),
               "NIZHO_AU_PERMS": str(PERMS), "NIZHO_AU_TODAY": "2026-12-30"}
        (self.t / "tmp").mkdir()
        r = subprocess.run(["bash", str(script)], env=env, capture_output=True, text=True, timeout=30)
        self.assertEqual(r.returncode, 143, r.stderr)
        self.assertEqual(self.mark(), {"day": "2026-12-30", "done": "0", "fails": "0"})
        self.assertEqual(list((self.t / "tmp").iterdir()), [], "the work folder is removed")

    def test_a_run_that_is_killed_counts(self):
        """SIGKILL (no memory left, power cut) runs no trap: the run was counted before anything was asked."""
        flatpak = self.t / "bin" / "flatpak"
        flatpak.write_text("#!/bin/sh\n[ \"$1\" = remote-ls ] && { echo remote-ls >> \"$T/flatpak.log\"; kill -KILL $PPID; "
                           "exit 1; }\n" + flatpak.read_text())
        stand_in = self.t / "bin" / "timeout"       # the script itself is the parent of the fake
        stand_in.write_text("#!/bin/sh\nshift\nexec \"$@\"\n")
        stand_in.chmod(0o755)
        for _ in range(8):
            self.run_script("2026-12-30")
        self.assertEqual(self.asked(), 6)

    def test_a_download_that_fails_starts_at_most_twice_a_day(self):
        (self.t / "update-fails").write_text("")
        for _ in range(8):
            self.run_script("2026-12-30")
        log = (self.t / "flatpak.log").read_text()
        self.assertEqual(sum(l.startswith("update ") for l in log.splitlines()), 2)

    @unittest.skipIf(os.geteuid() == 0, "root can write everywhere")
    def test_without_a_mark_nothing_is_asked(self):
        self.state.parent.mkdir(parents=True)
        self.state.parent.chmod(0o555)
        r = self.run_script("2026-12-30")
        self.state.parent.chmod(0o755)
        self.assertEqual((r.returncode, self.asked()), (1, 0))
        self.assertIn("nothing was asked", r.stderr)

    def test_the_switch_wins_over_the_mark(self):
        self.conf.parent.mkdir()
        self.conf.write_text("auto=off\n")
        self.run_script("2026-12-30")
        self.assertFalse(Path(str(self.state) + ".day").exists())
        self.assertEqual(self.asked(), 0)

    def test_a_damaged_mark_means_run(self):
        self.state.parent.mkdir(parents=True)
        for text in ("", "day=2026-12-30\ndone=yes\n", "done=1\n", "day=2026-12-30; rm -rf x\ndone=1\n",
                     "day=2026-12-30\ndone=0\nfails=$(id)\n", "\x00\xff"):
            Path(str(self.state) + ".day").write_bytes(text.encode("latin-1"))
            before = self.asked()
            self.run_script("2026-12-30")
            self.assertEqual(self.asked(), before + 1, repr(text))

    def test_timer_is_hourly_and_never_wakes_the_computer(self):
        units = SYSTEM / "systemd"
        timer = (units / "nizho-app-update.timer").read_text()
        lines = [l.strip() for l in timer.splitlines() if l.strip() and not l.lstrip().startswith("#")]
        self.assertIn("OnCalendar=hourly", lines)
        self.assertIn("Persistent=true", lines)
        self.assertFalse(any(l.startswith("WakeSystem") for l in lines))
        service = (units / "nizho-app-update.service").read_text()
        self.assertIn("ConditionACPower=true", service)
        gate = (units / "meeting-gate" / "50-nizho-meeting-user.conf").read_text()
        self.assertIn("nizho-meeting-wait --user", gate)


class PermsTest(unittest.TestCase):
    """nizho-app-update-perms: exit 0 same or fewer, 1 asks for more, 2 unreadable."""

    BASE = ("[Application]\nname=x\n\n[Context]\nshared=network;\nsockets=wayland;fallback-x11;\n"
            "filesystems=xdg-download:ro;~/Music;\n\n[Session Bus Policy]\norg.a.B=talk\n")

    def check(self, old, new):
        with tempfile.TemporaryDirectory() as d:
            (Path(d) / "old").write_text(old)
            (Path(d) / "new").write_text(new)
            return subprocess.run(["python3", "-I", str(PERMS), f"{d}/old", f"{d}/new"]).returncode

    def test_same(self):
        self.assertEqual(self.check(self.BASE, self.BASE), 0)

    def fs(self, entries):
        return self.BASE.replace("xdg-download:ro;~/Music;", entries)

    def test_negated_home_then_home_is_held(self):
        # Flatpak: "~" is "home", so installed grants no home, incoming grants it.
        self.assertEqual(self.check(self.fs("home;!~;"), self.fs("home;")), 2)

    def test_non_normalised_filesystem_holds_on_each_side(self):
        for bad in ("~", "!~", "home/x", "!home/x", "~/x/", "~/x/.", "~//x", "~/./x", "~/x/:ro",
                    "~/x:create/", "xdg-download/", "home/", "~/."):
            same = self.fs(bad + ";")
            self.assertEqual(self.check(self.BASE, same), 2, "incoming " + bad)
            self.assertEqual(self.check(same, self.BASE), 2, "installed " + bad)
            self.assertEqual(self.check(same, same), 2, "both " + bad)

    def test_canonical_filesystem_spellings_still_pass(self):
        same = self.fs("home;!~/x;~/Music/Sub:ro;xdg-download/Sub:create;")
        self.assertEqual(self.check(same, same), 0)
        self.assertEqual(self.check(self.fs("home;!home;"), self.fs("home;!home;")), 0)

    def test_filesystem_home_added(self):
        self.assertEqual(self.check(self.BASE, self.BASE.replace("~/Music;", "~/Music;home;")), 1)

    def test_filesystem_ro_to_rw(self):
        self.assertEqual(self.check(self.BASE, self.BASE.replace("xdg-download:ro", "xdg-download:rw")), 1)
        self.assertEqual(self.check(self.BASE, self.BASE.replace("xdg-download:ro", "xdg-download")), 1)

    def test_any_filesystem_change_holds_even_narrowing(self):
        # Was "rw to ro is fewer, exit 0"; folder access is now all-or-nothing: identical list or hold.
        self.assertEqual(self.check(self.BASE, self.BASE.replace("~/Music;", "~/Music:ro;")), 1)
        self.assertEqual(self.check(self.fs("home;"), self.fs("xdg-download;")), 1)
        self.assertEqual(self.check(self.BASE, self.BASE.replace("xdg-download:ro;~/Music;", "")), 1)

    def test_flatpak_split_and_negation_repros_hold(self):
        for old in ("home;!home:;", "home;!~:x;", "xdg-download;!xdg-download/:x;", "host;!host:reset;",
                    "home;!~/.ssh;", "home;!xdg-download;", "home;~/.ssh:ro;"):
            self.assertNotEqual(self.check(self.fs(old), self.fs(old.split(";")[0] + ";")), 0, old)

    def test_identical_filesystem_lists_with_negations_and_suffixes_pass(self):
        same = self.fs("home;!~/.ssh;xdg-download:ro;host:reset;~/x:create;")
        self.assertEqual(self.check(same, same), 0)
        self.assertEqual(self.check(same, self.fs("~/x:create;host:reset;xdg-download:ro;!~/.ssh;home;")), 1)  # order matters

    def test_new_socket_device_shared_feature(self):
        self.assertEqual(self.check(self.BASE, self.BASE.replace("sockets=wayland;", "sockets=wayland;pcsc;")), 1)
        self.assertEqual(self.check(self.BASE, self.BASE.replace("[Context]\n", "[Context]\ndevices=all;\n")), 1)
        self.assertEqual(self.check(self.BASE, self.BASE.replace("network;", "network;ipc;")), 1)
        self.assertEqual(self.check(self.BASE, self.BASE.replace("[Context]\n", "[Context]\nfeatures=devel;\n")), 1)

    def test_new_or_wider_bus_name(self):
        self.assertEqual(self.check(self.BASE, self.BASE + "org.c.D=talk\n"), 1)
        self.assertEqual(self.check(self.BASE, self.BASE.replace("org.a.B=talk", "org.a.B=own")), 1)
        self.assertEqual(self.check(self.BASE, self.BASE + "\n[System Bus Policy]\norg.e.F=talk\n"), 1)

    def test_bus_name_narrower_or_none_also_holds(self):
        # Was "narrower is not growth, exit 0": any permission difference now holds.
        self.assertEqual(self.check(self.BASE, self.BASE.replace("org.a.B=talk", "org.a.B=see")), 1)
        self.assertEqual(self.check(self.BASE, self.BASE + "org.c.D=none\n"), 1)

    def test_shrank_also_holds(self):
        new = self.BASE.replace("sockets=wayland;fallback-x11;", "sockets=wayland;")
        self.assertEqual(self.check(self.BASE, new), 1)

    def test_negated_entry_also_holds(self):
        self.assertEqual(self.check(self.BASE, self.BASE.replace("wayland;", "wayland;!x11;")), 1)

    def test_unreadable(self):
        self.assertEqual(self.check(self.BASE, ""), 2)
        self.assertEqual(self.check("", self.BASE), 2)
        self.assertEqual(self.check(self.BASE, "not metadata at all"), 2)
        self.assertEqual(subprocess.run(["python3", "-I", str(PERMS), "/nonexistent", "/nonexistent"]).returncode, 2)

    def test_guardian_reproduction_indented_keys_are_held(self):
        # configparser joins the indented lines onto unset-environment; GLib reads them as keys.
        evil = ("[Application]\nname=x\n\n[Context]\nshared=network;\nsockets=wayland;\n"
                "unset-environment=X;\n devices=all;\n filesystems=home;\n")
        self.assertEqual(self.check(self.BASE, evil), 2)
        self.assertEqual(self.check(evil, self.BASE), 2)
        tab = evil.replace("\n devices", "\n\tdevices").replace("\n filesystems", "\n\tfilesystems")
        self.assertEqual(self.check(self.BASE, tab), 2)

    def test_parser_differences_are_held(self):
        cases = {
            "default group": self.BASE + "\n[DEFAULT]\ndevices=all;\n",
            "backslash": self.BASE.replace("wayland;", "wayland;\\\n"),
            "backslash value": self.BASE.replace("wayland;", "way\\;land;"),
            "nul byte": self.BASE.replace("wayland;", "wayland;\x00devices=all;"),
            "carriage return": self.BASE.replace("[Context]\n", "[Context]\r\ndevices=all;\r\n"),
            "duplicate group": self.BASE + "\n[Context]\ndevices=all;\n",
            "duplicate key": self.BASE.replace("[Context]\n", "[Context]\nsockets=x11;\n"),
            "stray line": self.BASE.replace("[Context]\n", "[Context]\ndevices all;\n"),
            "key before any group": "devices=all;\n" + self.BASE,
            "trailing space after group": self.BASE.replace("[Context]\n", "[Context] \n"),
            "not utf-8": None,
        }
        for name, bad in cases.items():
            with self.subTest(case=name):
                if bad is None:
                    with tempfile.TemporaryDirectory() as d:
                        (Path(d) / "old").write_text(self.BASE)
                        (Path(d) / "new").write_bytes(self.BASE.encode() + b"# \xff\xfe\n")
                        rc = subprocess.run(["python3", "-I", str(PERMS), f"{d}/old", f"{d}/new"]).returncode
                    self.assertEqual(rc, 2)
                else:
                    self.assertEqual(self.check(self.BASE, bad), 2)
                    self.assertEqual(self.check(bad, self.BASE), 2)

    def test_plain_files_with_comments_and_blank_lines_still_parse(self):
        new = "# a comment\n" + self.BASE.replace("[Context]\n", "\n[Context]\n# note\n")
        self.assertEqual(self.check(self.BASE, new), 0)

    def test_without_gi_the_update_is_held(self):
        # Fail closed: when GLib cannot be imported the checker must not say "nothing new".
        with tempfile.TemporaryDirectory() as d:
            (Path(d) / "gi").mkdir()
            (Path(d) / "gi" / "__init__.py").write_text("raise ImportError('no gi')\n")
            (Path(d) / "old").write_text(self.BASE)
            (Path(d) / "new").write_text(self.BASE)
            env = {"PYTHONPATH": d, "PATH": "/usr/bin:/bin"}
            # -I ignores PYTHONPATH, so run the checker's code through a small wrapper instead.
            code = ("import sys; sys.dont_write_bytecode = True; sys.path.insert(0, sys.argv[1]); sys.argv = ['x', sys.argv[2], sys.argv[3]];"
                    "import importlib.machinery as m, importlib.util as u;"
                    "l = m.SourceFileLoader('perms', %r); sp = u.spec_from_loader('perms', l);"
                    "mod = u.module_from_spec(sp); l.exec_module(mod); sys.exit(mod.main(sys.argv))" % str(PERMS))
            rc = subprocess.run(["python3", "-c", code, d, f"{d}/old", f"{d}/new"], env=env).returncode
        self.assertEqual(rc, 2)

    def test_whitespace_inside_a_list_item_is_held(self):
        # "dri; all;" read by Flatpak is the item " all", not "all"; a later "dri;all;" would be a
        # new device, and Python's strip() used to hide it.
        old = self.BASE.replace("[Context]\n", "[Context]\ndevices=dri; all;\n")
        new = self.BASE.replace("[Context]\n", "[Context]\ndevices=dri;all;\n")
        self.assertEqual(self.check(old, new), 2)
        self.assertEqual(self.check(new, old), 2)
        self.assertEqual(self.check(self.BASE, self.BASE.replace("wayland;", "wayland; ;")), 2)
        spaced = self.BASE.replace("org.a.B=talk", "org.a.B=talk ")
        self.assertEqual(self.check(self.BASE, spaced), 2)

    def test_unknown_bus_level_is_compared_as_text(self):
        old = self.BASE + "org.x.Evil=bogus\n"
        self.assertEqual(self.check(old, self.BASE + "org.x.Evil=own\n"), 1)
        self.assertEqual(self.check(old, old), 0)
        self.assertEqual(self.check(self.BASE, old), 1)

    def test_negation_is_applied_in_order(self):
        old = self.BASE.replace("[Context]\n", "[Context]\nsockets=x11;!x11;\n").replace("sockets=wayland;fallback-x11;\n", "")
        self.assertEqual(self.check(old, old.replace("sockets=x11;!x11;", "sockets=x11;")), 1)
        # added then removed again: the entries differ, held
        self.assertEqual(self.check(self.BASE, self.BASE.replace("wayland;", "wayland;pcsc;!pcsc;")), 1)
        # removed then added back: it does hold it
        self.assertEqual(self.check(self.BASE, self.BASE.replace("wayland;", "wayland;!pcsc;pcsc;")), 1)
        fs_old = self.BASE.replace("~/Music;", "~/Music;home;!home;")
        self.assertEqual(self.check(fs_old, self.BASE.replace("~/Music;", "~/Music;home;")), 1)
        # folder lists differ: held (any change to folder access holds)
        self.assertEqual(self.check(self.BASE, self.BASE.replace("~/Music;", "~/Music;home;!home;")), 1)

    R5 = "[Application]\nname=org.example.App\nruntime=org.freedesktop.Platform/x86_64/24.08\n\n[Context]\n"

    def test_round5_repros_all_hold(self):
        self.assertEqual(self.check(self.R5 + "filesystems=~/x;!~/x;\n", self.R5 + "filesystems=!~/x;~/x;\n"), 1, "o1/n1")
        self.assertEqual(self.check(self.R5 + "filesystems=~/x;~/x:ro;\n", self.R5 + "filesystems=~/x:ro;~/x;\n"), 1, "o2/n2")
        self.assertEqual(self.check(self.R5 + "sockets=wayland;x11;if:x11:!has-wayland;\n", self.R5 + "sockets=wayland;x11;\n"), 1, "o3/n3")
        self.assertEqual(self.check(self.R5 + "sockets=wayland;x11;if:x11:!has-wayland;\n", self.R5 + "sockets=wayland;if:x11:!has-wayland;x11;\n"), 1, "o4/n4")
        self.assertEqual(self.check(self.R5 + "sockets=wayland;\n", self.R5 + "sockets=wayland;\n\n[USB Devices]\nenumerable-devices=all;\n"), 1, "o5/n5")
        self.assertEqual(self.check(self.R5 + "sockets=wayland;\n", self.R5 + "sockets=wayland;\n\n[Policy Tracker3]\ndbus=org.freedesktop.Tracker3.Miner.Files;\n"), 1, "o6/n6")
        # [Environment] is compared too (LD_PRELOAD); only the free keys below may differ
        self.assertEqual(self.check(self.R5 + "sockets=wayland;\n", self.R5 + "sockets=wayland;\n\n[Environment]\nLD_PRELOAD=/app/x.so\n"), 1)

    def test_bus_policy_values_are_compared_whole(self):
        # Flatpak ignores "talk;" (not an exact level), so dropping the ";" grants access
        app = "[Application]\nname=org.example.App\nruntime=org.freedesktop.Platform/x86_64/24.08\n\n"
        for group, old, new in (("Session Bus Policy", "org.freedesktop.secrets=talk;", "org.freedesktop.secrets=talk"),
                                ("System Bus Policy", "org.freedesktop.NetworkManager=own;", "org.freedesktop.NetworkManager=own"),
                                ("Session Bus Policy", "org.freedesktop.Flatpak=;talk", "org.freedesktop.Flatpak=talk")):
            self.assertEqual(self.check(app + f"[{group}]\n{old}\n", app + f"[{group}]\n{new}\n"), 1, old)

    def test_identical_metadata_with_all_groups_passes(self):
        full = (self.R5 + "sockets=wayland;\nfilesystems=home;!~/.ssh;\nunset-environment=X;\n\n[Environment]\nA=b\n\n"
                "[USB Devices]\nenumerable-devices=all;\n\n[Policy Tracker3]\ndbus=x;\n\n[Session Bus Policy]\norg.a.B=talk\n")
        self.assertEqual(self.check(full, full), 0)

    def test_change_only_in_a_free_key_passes(self):
        old = self.R5 + "sockets=wayland;\n\n[Build]\nbuilt-extensions=x;\n"
        new = (old.replace("24.08", "25.08").replace("name=org.example.App", "name=org.example.App\ncommand=run")
               .replace("built-extensions=x;", "built-extensions=y;") + "\n[Extension org.example.App.Ext]\ndirectory=ext\n")
        self.assertEqual(self.check(old, new), 0)

    def test_unknown_group_added_holds(self):
        self.assertEqual(self.check(self.BASE, self.BASE + "\n[Something New]\nkey=v\n"), 1)

    def test_runtime_metadata_with_no_context(self):
        rt = "[Runtime]\nname=org.freedesktop.Platform\n"
        self.assertEqual(self.check(rt, rt), 0)



if __name__ == "__main__":
    unittest.main()
