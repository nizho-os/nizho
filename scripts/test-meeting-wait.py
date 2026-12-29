#!/usr/bin/env python3
"""Exercise nizho-meeting-wait with a fake loginctl, a fake systemctl and a fake sleep.

Nothing real is queried or changed. Run: python3 -I scripts/test-meeting-wait.py
"""

import os
import subprocess
import tempfile
import unittest
from pathlib import Path

SCRIPT = Path(__file__).resolve().parent.parent / "system" / "nizho-meeting-wait"

# Sessions come from $T/sessions, one per line: "id user active remote seat class".
FAKE_LOGINCTL = r'''#!/bin/sh
[ -e "$NIZHO_TEST_DIR/loginctl-broken" ] && exit 1
case "$1" in
list-sessions) while read -r id user _; do echo "$id 1000 $user seat0 -"; done < "$NIZHO_TEST_DIR/sessions" ;;
show-session)
  while read -r id user active remote seat class; do
    [ "$id" = "$2" ] && printf 'Name=%s\nActive=%s\nRemote=%s\nSeat=%s\nClass=%s\n' "$user" "$active" "$remote" "$seat" "$class"
  done < "$NIZHO_TEST_DIR/sessions" ;;
esac
'''
# `is-active` answers "on" for the first $T/on-for calls, then "off". Logs every call.
FAKE_SYSTEMCTL = r'''#!/bin/sh
echo "$@" >> "$NIZHO_TEST_DIR/systemctl.log"
c="$NIZHO_TEST_DIR/calls"; i=$(cat "$c" 2>/dev/null || echo 0); i=$((i + 1)); echo $i > "$c"
[ "$i" -le "$(cat "$NIZHO_TEST_DIR/on-for" 2>/dev/null || echo 0)" ]
'''
FAKE_SLEEP = r'''#!/bin/sh
echo "$@" >> "$NIZHO_TEST_DIR/sleep.log"
'''

LOCAL = "c1 kim yes no seat0 user"


class MeetingWaitTest(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.dir = Path(self.tmp.name)
        for name, body in (("loginctl", FAKE_LOGINCTL), ("systemctl", FAKE_SYSTEMCTL), ("sleep", FAKE_SLEEP)):
            p = self.dir / name
            p.write_text(body)
            p.chmod(0o755)

    def tearDown(self):
        self.tmp.cleanup()

    def run_script(self, sessions=(), on_for=0, args=(), limit=0):
        (self.dir / "sessions").write_text("".join(s + "\n" for s in sessions))
        (self.dir / "on-for").write_text(str(on_for))
        env = dict(os.environ, NIZHO_TEST_DIR=str(self.dir), NIZHO_LOGINCTL=str(self.dir / "loginctl"),
                   NIZHO_SYSTEMCTL=str(self.dir / "systemctl"), NIZHO_SLEEP=str(self.dir / "sleep"),
                   NIZHO_LIMIT=str(limit))
        return subprocess.run(["sh", str(SCRIPT), *args], env=env, capture_output=True, text=True, timeout=30)

    def sleeps(self):
        f = self.dir / "sleep.log"
        return f.read_text().splitlines() if f.exists() else []

    def calls(self):
        f = self.dir / "systemctl.log"
        return f.read_text().splitlines() if f.exists() else []

    def test_no_session_passes_at_once(self):
        r = self.run_script([])
        self.assertEqual((r.returncode, self.sleeps(), self.calls()), (0, [], []))

    def test_waits_while_on_then_passes(self):
        r = self.run_script([LOCAL], on_for=3)
        self.assertEqual(r.returncode, 0, r.stderr)
        self.assertEqual(self.sleeps(), ["30"] * 3)
        self.assertEqual(self.calls()[0], "--user --machine=kim@.host is-active --quiet nizho-meeting.service")
        self.assertEqual(r.stdout.count("waiting"), 1)

    def test_off_passes_at_once(self):
        r = self.run_script([LOCAL], on_for=0)
        self.assertEqual((r.returncode, self.sleeps()), (0, []))

    def test_only_the_local_active_seat0_user_counts(self):
        for s in ("c2 kim no no seat0 user", "c2 kim yes yes seat0 user", "c2 kim yes no seat1 user",
                  "c2 kim yes no seat0 greeter"):
            with self.subTest(s=s):
                (self.dir / "calls").unlink(missing_ok=True)
                r = self.run_script([s], on_for=99)
                self.assertEqual((r.returncode, self.sleeps(), self.calls()), (0, [], []))

    def test_second_session_is_found(self):
        r = self.run_script(["c9 sam no no seat0 user", LOCAL], on_for=1)
        self.assertEqual(r.returncode, 0)
        self.assertEqual(self.sleeps(), ["30"])
        self.assertIn("--machine=kim@.host", self.calls()[0])

    def test_broken_loginctl_passes(self):
        (self.dir / "loginctl-broken").write_text("")
        r = self.run_script([LOCAL], on_for=99)
        self.assertEqual((r.returncode, self.sleeps()), (0, []))

    def test_user_mode_checks_own_manager(self):
        r = self.run_script([], on_for=2, args=["--user"])
        self.assertEqual(r.returncode, 0)
        self.assertEqual(self.sleeps(), ["30"] * 2)
        self.assertEqual(self.calls()[0], "--user is-active --quiet nizho-meeting.service")

    def test_test_limit_gives_up(self):
        r = self.run_script([LOCAL], on_for=999, limit=4)
        self.assertEqual(r.returncode, 0)
        self.assertIn("gave up", r.stdout)
        self.assertEqual(len(self.sleeps()), 3)

    def test_bad_argument_does_not_block(self):
        for bad in (["--now"], ["--hours"], ["--hours", "0"], ["--hours", "x"], ["--hours", "-1"], ["--hours", "100"],
                    ["--hours", "6", "extra"], ["--user", "--now"]):
            with self.subTest(bad=bad):
                r = self.run_script([LOCAL], on_for=99, args=bad)
                self.assertEqual((r.returncode, self.sleeps()), (0, []))

    def test_with_hours_the_job_goes_ahead_although_meeting_mode_stays_on(self):
        r = self.run_script([LOCAL], on_for=10**6, args=["--hours", "6"])
        self.assertEqual(r.returncode, 0, r.stderr)
        self.assertEqual(self.sleeps(), ["30"] * 720, "six hours in steps of 30 seconds")
        self.assertIn("still on after 6 hours; going ahead", r.stdout)

    def test_with_hours_it_still_passes_as_soon_as_meeting_mode_ends(self):
        r = self.run_script([LOCAL], on_for=2, args=["--hours", "6"])
        self.assertEqual((r.returncode, self.sleeps()), (0, ["30"] * 2))
        self.assertNotIn("going ahead", r.stdout)

    def test_without_hours_nothing_ends_the_wait(self):
        r = self.run_script([LOCAL], on_for=10**6, limit=1500)
        self.assertEqual(len(self.sleeps()), 1499, "past six hours and still waiting")
        self.assertIn("test limit", r.stdout)

    def test_only_the_update_download_has_the_limit(self):
        gate = SCRIPT.parent / "systemd" / "meeting-gate"
        update = (gate / "50-nizho-meeting-update.conf").read_text()
        # The download unit waits once, with the limit: a second wait would add to the six hours, or have no end.
        download = update + (gate.parent / "bootc-fetch-apply-updates.service.d" / "20-nizho-update-gate.conf").read_text()
        self.assertEqual([l for l in download.splitlines() if l.startswith("Exec") and "nizho-meeting-wait" in l],
                         ["ExecCondition=+/usr/libexec/nizho-meeting-wait --hours 6"])
        self.assertIn("TimeoutStartSec=infinity", update, "the wait is not a failure of the download")
        self.assertIn("ExecStartPre=+/usr/libexec/nizho-meeting-wait\n", (gate / "50-nizho-meeting.conf").read_text())
        containerfile = (SCRIPT.parent.parent / "Containerfile").read_text()
        self.assertIn("COPY system/systemd/meeting-gate/50-nizho-meeting-update.conf "
                      "/usr/lib/systemd/system/bootc-fetch-apply-updates.service.d/50-nizho-meeting.conf\n", containerfile)
        self.assertEqual(containerfile.count("meeting-gate/50-nizho-meeting.conf "), 5, "the other jobs wait as before")


if __name__ == "__main__":
    unittest.main()
