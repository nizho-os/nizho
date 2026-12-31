#!/usr/bin/env python3
"""The remote-login helper against fake firewall-cmd, systemctl, systemd-run and sshd; never touches the machine.

    python3 -I scripts/test-remote-login.py
"""
import os
import stat
import subprocess
import tempfile
import unittest
from pathlib import Path

HELPER = Path(__file__).resolve().parent.parent / "system" / "nizho-remote-login"

# One fake for all four commands, told apart by $0. firewall-cmd keeps runtime/permanent service lists of the
# zone it is given; systemctl keeps enabled/active/timer flags. FAKE_FAIL=<word> makes the call whose arguments
# contain that word fail. Like the real one, sshd -t fails until the host keys exist.
FAKE = r'''#!/bin/sh
d=$FAKE_DIR
me=${0##*/}
echo "$me $*" >> "$d/log"
case " $me $* " in *" ${FAKE_FAIL:-@@} "*) exit 1 ;; esac
case $me in
  firewall-cmd)
    list=$d/runtime; zone=
    for a in "$@"; do case $a in --permanent) list=$d/permanent ;; --zone=*) zone=${a#--zone=} ;; esac; done
    [ "$zone" = nizho-home ] || exit 2
    touch "$list"
    for a in "$@"; do case $a in
      --add-service=*) grep -qx "${a#*=}" "$list" || echo "${a#*=}" >> "$list" ;;
      --remove-service=*) grep -vx "${a#*=}" "$list" > "$list.n"; mv "$list.n" "$list" ;;
    esac; done ;;
  systemctl)
    case "$*" in
      "enable --now sshd.service") touch "$d/sshd-enabled" "$d/sshd-active" ;;
      "disable --now sshd.service") rm -f "$d/sshd-enabled" "$d/sshd-active" ;;
      "stop sshd.service") rm -f "$d/sshd-active" ;;
      "kill sshd.service") [ -e "$d/sshd-active" ] || exit 1; rm -f "$d/tunnel" ;;
      "reload sshd.service") ;;
      "start sshd-keygen.target") touch "$d/hostkeys"
        if [ -n "${FAKE_EMPTY_KEY:-}" ]; then : > "$d/ssh_host_ed25519_key"; else echo key > "$d/ssh_host_ed25519_key"; fi ;;
      "stop nizho-remote-login-off.timer") rm -f "$d/timer" ;;
      "is-active --quiet nizho-remote-login-off.timer") [ -e "$d/timer" ] ;;
      "is-active --quiet systemd-logind") [ -z "${FAKE_AT_BOOT:-}" ] ;;
      *) exit 2 ;;
    esac ;;
  systemd-run)
    if [ -n "${FAKE_NOTE_STATE:-}" ]; then
      if [ -e "$FAKE_NOTE_STATE" ]; then echo present; else echo absent; fi > "$d/flag-at-timer"
    fi
    # Like the real one (seen with systemd 261): a service that failed keeps its name until a restart, unless
    # it was started with --collect.
    case " $* " in *" --collect "*) ;; *) [ ! -e "$d/off-failed" ] || exit 1 ;; esac
    touch "$d/timer" ;;
  sshd) [ "$*" = "-t" ] || exit 2; [ -e "$d/hostkeys" ] ;;
  loginctl)
    touch "$d/sessions"
    case $1 in
      list-sessions) while read -r id service; do echo "$id 1000 mala - pts/0"; done < "$d/sessions" ;;
      show-session) [ "$3 $4 $5" = "-p Service --value" ] || exit 2
        while read -r id service; do [ "$id" = "$2" ] && echo "$service"; done < "$d/sessions" ;;
      terminate-session) grep -v "^$2 " "$d/sessions" > "$d/sessions.n"; mv "$d/sessions.n" "$d/sessions" ;;
      *) exit 2 ;;
    esac ;;
esac
'''


class RemoteLogin(unittest.TestCase):
    def setUp(self):
        self._tmp = tempfile.TemporaryDirectory(prefix="nizho-remote-login-test-")
        self.dir = Path(self._tmp.name)
        for name in ("firewall-cmd", "systemctl", "systemd-run", "sshd", "loginctl"):
            f = self.dir / name
            f.write_text(FAKE)
            f.chmod(f.stat().st_mode | stat.S_IXUSR)
        self.state = self.dir / "etc" / "remote-login"
        self.dropin = self.dir / "sshd_config.d" / "10-nizho-remote-login.conf"
        self.offat = self.dir / "etc" / "remote-login-off-at"

    def tearDown(self):
        self._tmp.cleanup()

    def run_helper(self, *args, **env):
        d = self.dir
        e = {"PATH": os.environ["PATH"], "FAKE_DIR": str(d), "NIZHO_REMOTE_LOGIN_TEST": "1",
             "NIZHO_REMOTE_LOGIN_STATE": str(self.state), "NIZHO_REMOTE_LOGIN_DROPIN": str(self.dropin),
             "NIZHO_REMOTE_LOGIN_OFFAT": str(self.offat), "NIZHO_REMOTE_LOGIN_NOW": "1000000", "NIZHO_REMOTE_LOGIN_KEYS": str(d),
             "NIZHO_FIREWALL_CMD": str(d / "firewall-cmd"), "NIZHO_SYSTEMCTL": str(d / "systemctl"),
             "NIZHO_SYSTEMD_RUN": str(d / "systemd-run"), "NIZHO_SSHD": str(d / "sshd"),
             "NIZHO_LOGINCTL": str(d / "loginctl"), **env}
        return subprocess.run(["sh", str(HELPER), *args], env=e, capture_output=True, text=True)

    def services(self, which):
        p = self.dir / which
        return p.read_text().split() if p.exists() else []

    def assert_closed(self):
        self.assertFalse((self.dir / "tunnel").exists(), "a connection without a session went on")
        self.assertFalse(self.state.exists())
        self.assertEqual(self.services("runtime"), [])
        self.assertEqual(self.services("permanent"), [])
        self.assertFalse((self.dir / "sshd-active").exists())
        self.assertFalse((self.dir / "sshd-enabled").exists())
        self.assertFalse(self.dropin.exists())
        self.assertFalse(self.offat.exists())

    def sessions(self):
        return (self.dir / "sessions").read_text().split("\n")[:-1]

    def test_off_signs_out_who_came_in_through_ssh_and_nobody_else(self):
        # sshd.service has KillMode=process, so stopping it leaves these; the desktop and a console stay.
        self.run_helper("on")
        (self.dir / "sessions").write_text("2 sddm\n7 sshd\nc3 login\n12 sshd\n")
        r = self.run_helper("off")
        self.assertEqual(r.returncode, 0, r.stderr)
        self.assertEqual(self.sessions(), ["2 sddm", "c3 login"])
        self.assert_closed()
        log = (self.dir / "log").read_text().splitlines()
        self.assertLess(log.index("systemctl disable --now sshd.service"), log.index("loginctl terminate-session 7"),
                        "nobody new can come in while the old ones are signed out")

    def test_off_ends_a_connection_that_has_no_session(self):
        # "ssh -N -D" signs nobody in, so logind knows no session: the connection is a process of sshd.service.
        self.run_helper("on")
        (self.dir / "tunnel").write_text("")
        r = self.run_helper("off")
        self.assertEqual(r.returncode, 0, r.stderr)
        self.assert_closed()
        log = (self.dir / "log").read_text().splitlines()
        self.assertLess(log.index("systemctl kill sshd.service"), log.index("systemctl disable --now sshd.service"))
        # Off when it is off already: nothing to kill, and that is no failure.
        self.assertEqual(self.run_helper("off").returncode, 0)

    def test_the_hour_ending_signs_them_out_too(self):
        self.run_helper("on", "1h")
        (self.dir / "sessions").write_text("7 sshd\n")
        r = self.run_helper("resume", NIZHO_REMOTE_LOGIN_NOW="1003601")
        self.assertEqual(r.returncode, 0, r.stderr)
        self.assertEqual(self.sessions(), [])
        self.assert_closed()

    def test_a_failed_on_signs_them_out_as_well(self):
        self.run_helper("on")
        (self.dir / "sessions").write_text("7 sshd\n2 sddm\n")
        r = self.run_helper("on", "passwords", FAKE_FAIL="--add-service=ssh")
        self.assertNotEqual(r.returncode, 0)
        self.assertEqual(self.sessions(), ["2 sddm"])
        self.assert_closed()

    def test_off_says_so_when_somebody_could_not_be_signed_out(self):
        self.run_helper("on")
        (self.dir / "sessions").write_text("7 sshd\n")
        r = self.run_helper("off", FAKE_FAIL="terminate-session")
        self.assertEqual(r.returncode, 1)
        self.assertIn("could not be signed out", r.stderr)
        self.assert_closed()

    def test_off_says_so_when_logind_runs_and_does_not_give_its_list(self):
        self.run_helper("on")
        (self.dir / "sessions").write_text("7 sshd\n")
        r = self.run_helper("off", FAKE_FAIL="list-sessions")
        self.assertEqual(r.returncode, 1)
        self.assertIn("could not be signed out", r.stderr)
        self.assert_closed()

    def test_off_works_before_logind_answers_and_names_no_real_program_in_a_test(self):
        self.run_helper("on")
        r = self.run_helper("off", FAKE_FAIL="list-sessions", FAKE_AT_BOOT="1")
        self.assertEqual(r.returncode, 0, r.stderr)
        self.assert_closed()
        text = HELPER.read_text()
        self.assertIn("LOGINCTL=${NIZHO_LOGINCTL:-false}", text)

    def test_on_opens_ssh_at_home_with_keys_only(self):
        r = self.run_helper("on")
        self.assertEqual(r.returncode, 0, r.stderr)
        self.assertEqual(self.state.read_text(), "on")
        self.assertEqual(self.services("runtime"), ["ssh"])
        self.assertEqual(self.services("permanent"), ["ssh"])
        self.assertTrue((self.dir / "sshd-active").exists())
        conf = self.dropin.read_text().splitlines()
        for line in ("PermitRootLogin no", "PasswordAuthentication no", "KbdInteractiveAuthentication no"):
            self.assertIn(line, conf)
        self.assertEqual(stat.S_IMODE(self.dropin.stat().st_mode), 0o644)
        self.assertEqual(self.run_helper("status").stdout.split(), ["on", "keys"])

    def test_a_fresh_install_gets_its_host_keys_before_the_settings_are_checked(self):
        self.assertFalse((self.dir / "hostkeys").exists())
        r = self.run_helper("on")
        self.assertEqual(r.returncode, 0, r.stderr)
        log = (self.dir / "log").read_text().splitlines()
        self.assertLess(log.index("systemctl start sshd-keygen.target"), log.index("sshd -t"))

    def test_nothing_opens_when_the_host_keys_cannot_be_made(self):
        r = self.run_helper("on", FAKE_FAIL="sshd-keygen.target")
        self.assertNotEqual(r.returncode, 0)
        self.assertIn("SSH keys", r.stderr)
        self.assert_closed()

    def test_nothing_opens_when_the_key_service_ends_well_without_a_key(self):
        r = self.run_helper("on", FAKE_EMPTY_KEY="1")
        self.assertNotEqual(r.returncode, 0)
        self.assertIn("SSH keys", r.stderr)
        self.assert_closed()
        self.assertNotIn("sshd -t", (self.dir / "log").read_text())

    def test_passwords_only_when_asked(self):
        self.run_helper("on", "passwords")
        self.assertIn("PasswordAuthentication yes", self.dropin.read_text().splitlines())
        self.assertIn("PermitRootLogin no", self.dropin.read_text().splitlines())
        self.assertEqual(self.run_helper("status").stdout.split(), ["on", "passwords"])

    def test_one_hour_timer(self):
        self.run_helper("on", "1h")
        self.assertIn("--on-active=3600s", (self.dir / "log").read_text())
        self.assertEqual(self.offat.read_text(), "1003600")
        self.assertEqual(self.run_helper("status").stdout.split(), ["on", "keys", "1h"])
        self.run_helper("off")
        self.assertFalse((self.dir / "timer").exists(), "off cancels the timer")

    def test_one_hour_works_again_after_a_timed_off_that_failed(self):
        self.run_helper("on", "1h")
        r = self.run_helper("off", FAKE_FAIL="--remove-service=ssh")    # as the timer runs it
        self.assertEqual(r.returncode, 1)
        (self.dir / "off-failed").write_text("")
        r = self.run_helper("on", "1h")
        self.assertEqual(r.returncode, 0, r.stderr)
        self.assertEqual(self.run_helper("status").stdout.split(), ["on", "keys", "1h"])

    @unittest.skipIf(os.geteuid() == 0, "root can write everywhere")
    def test_the_hour_ends_although_the_flag_cannot_be_removed(self):
        self.run_helper("on", "1h")
        self.state.parent.chmod(0o555)
        r = self.run_helper("off")
        self.state.parent.chmod(0o755)
        self.assertEqual(r.returncode, 1)
        self.assertIn("could not be saved", r.stderr)
        self.assertEqual(self.services("runtime"), [], "the port is closed although the flag stayed")
        self.assertFalse((self.dir / "sshd-active").exists())
        self.assertTrue(self.offat.exists(), "the next start tries again")
        self.assertEqual(self.run_helper("resume", NIZHO_REMOTE_LOGIN_NOW="1009999").returncode, 0)
        self.assert_closed()

    def test_the_server_stops_although_disable_cannot_be_saved(self):
        self.run_helper("on", "1h")
        r = self.run_helper("off", FAKE_FAIL="disable --now sshd.service")
        self.assertEqual(r.returncode, 1)
        self.assertFalse((self.dir / "sshd-active").exists())

    def test_the_timer_also_ends_at_the_wall_clock_time(self):
        # Two triggers, first one wins: monotonic (a changed clock does not move it) and wall clock (counts sleep).
        self.run_helper("on", "1h")
        line = [l for l in (self.dir / "log").read_text().splitlines() if l.startswith("systemd-run")][-1]
        self.assertIn("--on-active=3600s", line)
        self.assertIn("--on-calendar=1970-01-12 14:46:40 UTC", line)

    def test_one_hour_does_not_start_when_the_timer_cannot_be_set_up(self):
        r = self.run_helper("on", "passwords", "1h", FAKE_FAIL="systemd-run")
        self.assertEqual(r.returncode, 1, "Settings must see the failure")
        self.assertIn("remote login is off", r.stderr)
        self.assert_closed()
        self.assertEqual(self.run_helper("status").stdout.split(), ["off", "keys"])

    def test_one_hour_over_an_open_ended_on_turns_off_when_the_timer_cannot_be_set_up(self):
        self.run_helper("on")
        r = self.run_helper("on", "1h", FAKE_FAIL="systemd-run")
        self.assertEqual(r.returncode, 1)
        self.assert_closed()

    def test_a_failed_change_while_on_for_an_hour_does_not_leave_it_on_without_the_timer(self):
        # "on" stops the old timer first. Whatever fails after that, nothing may stay open.
        # The fake fails every call that has the word, the closing ones too, so what that word names
        # is left out of the check; the flag, the timer and everything else must be closed.
        for step, stuck in (("-t", ()), ("--add-service=ssh", ()), ("systemd-run", ()),
                            ("--permanent", ("permanent",)), ("sshd.service", ("sshd",)), ("dropin", ("dropin",))):
            with self.subTest(step=step):
                self.run_helper("off")
                self.assertEqual(self.run_helper("on", "1h").returncode, 0)
                if step == "dropin":   # the settings file can be neither written nor removed
                    self.dropin.parent.chmod(0o555)
                    r = self.run_helper("on", "passwords", "1h")
                    self.dropin.parent.chmod(0o755)
                else:
                    r = self.run_helper("on", "passwords", "1h", FAKE_FAIL=step)
                self.assertEqual(r.returncode, 1)
                self.assertNotIn("nothing was changed", r.stderr)
                self.assertIn("remote login is off", r.stderr)
                self.assertFalse(self.state.exists(), "the flag is cleared")
                self.assertFalse((self.dir / "timer").exists())
                self.assertFalse(self.offat.exists())
                self.assertEqual(self.services("runtime"), [], "the port is closed in the running firewall")
                if "permanent" not in stuck:
                    self.assertEqual(self.services("permanent"), [])
                if "sshd" not in stuck:
                    self.assertFalse((self.dir / "sshd-active").exists())
                if "dropin" not in stuck:
                    self.assertFalse(self.dropin.exists())
                else:
                    self.assertNotIn("PasswordAuthentication yes", self.dropin.read_text(), "the old file, not a half-written one")

    def test_the_timer_is_in_place_before_the_flag_says_on(self):
        self.run_helper("on", "1h", FAKE_NOTE_STATE=str(self.state))
        self.assertEqual((self.dir / "flag-at-timer").read_text().strip(), "absent")
        self.assertEqual(self.state.read_text(), "on")

    def test_resume_with_the_clock_set_back_turns_everything_off(self):
        # Two days behind: the stored time would give a 49-hour timer. More than the hour left is never honoured.
        self.run_helper("on", "1h")
        (self.dir / "timer").unlink()
        r = self.run_helper("resume", NIZHO_REMOTE_LOGIN_NOW=str(1000000 - 2 * 86400))
        self.assertEqual(r.returncode, 0, r.stderr)
        self.assert_closed()
        self.assertNotIn("--on-active=176400s", (self.dir / "log").read_text())

    def test_resume_turns_everything_off_when_the_timer_cannot_be_restarted(self):
        self.run_helper("on", "1h")
        (self.dir / "timer").unlink()
        self.run_helper("resume", NIZHO_REMOTE_LOGIN_NOW="1001800", FAKE_FAIL="systemd-run")
        self.assert_closed()

    def test_on_without_the_hour_forgets_an_old_limit(self):
        self.run_helper("on", "1h")
        self.run_helper("on")
        self.assertFalse(self.offat.exists())

    def test_resume_after_a_restart_restarts_the_timer_for_the_time_left(self):
        self.run_helper("on", "1h")
        (self.dir / "timer").unlink()  # a restart loses the transient timer
        r = self.run_helper("resume", NIZHO_REMOTE_LOGIN_NOW="1001800")
        self.assertEqual(r.returncode, 0, r.stderr)
        self.assertIn("--on-active=1800s", (self.dir / "log").read_text())
        self.assertEqual(self.run_helper("status").stdout.split(), ["on", "keys", "1h"])

    def test_resume_past_the_limit_turns_everything_off(self):
        self.run_helper("on", "passwords", "1h")
        r = self.run_helper("resume", NIZHO_REMOTE_LOGIN_NOW="1003600")
        self.assertEqual(r.returncode, 0, r.stderr)
        self.assert_closed()

    def test_resume_with_a_broken_limit_file_turns_everything_off(self):
        self.run_helper("on", "1h")
        self.offat.write_text("soon")
        self.run_helper("resume")
        self.assert_closed()

    def test_resume_without_a_limit_changes_nothing(self):
        self.run_helper("on")
        before = (self.dir / "log").read_text()
        self.assertEqual(self.run_helper("resume").returncode, 0)
        self.assertEqual(self.state.read_text(), "on")
        self.assertEqual((self.dir / "log").read_text(), before)

    def test_off_closes_everything(self):
        self.run_helper("on", "passwords", "1h")
        r = self.run_helper("off")
        self.assertEqual(r.returncode, 0, r.stderr)
        self.assert_closed()
        self.assertEqual(self.run_helper("status").stdout.split(), ["off", "keys"])

    def test_the_flag_is_written_last_and_cleared_first(self):
        self.run_helper("on")
        log = (self.dir / "log").read_text()
        self.assertLess(log.index("--add-service=ssh"), log.index("enable --now"))
        # A failure at the last step before the flag leaves everything closed.
        for step in ("--permanent", "--add-service=ssh", "sshd.service", "-t"):
            self.run_helper("off")
            (self.dir / "log").unlink()
            r = self.run_helper("on", FAKE_FAIL=step)
            self.assertEqual(r.returncode, 1, step)
            self.assert_closed()

    def test_off_reports_but_keeps_the_flag_off_when_the_firewall_is_down(self):
        self.run_helper("on")
        r = self.run_helper("off", FAKE_FAIL="--remove-service=ssh")
        self.assertEqual(r.returncode, 1)
        self.assertFalse(self.state.exists(), "the flag never vouches for an open port")

    def test_only_the_home_zone_is_touched(self):
        self.run_helper("on")
        self.run_helper("off")
        for line in (self.dir / "log").read_text().splitlines():
            if line.startswith("firewall-cmd"):
                self.assertIn("--zone=nizho-home", line.split())
                for bad in ("--add-port", "--set-default-zone", "--reload", "--direct", "--panic"):
                    self.assertNotIn(bad, line)

    def test_bad_usage(self):
        for args in ((), ("on", "everything"), ("on", "passwords", "1h", "x"), ("off", "now"), ("status", "x"), ("resume", "x"), ("open",)):
            self.assertEqual(self.run_helper(*args).returncode, 2, args)
        self.assertFalse(self.state.exists())

    def test_needs_root_outside_tests(self):
        if os.geteuid() == 0:
            self.skipTest("running as root")
        r = subprocess.run(["sh", str(HELPER), "on"], env={"PATH": os.environ["PATH"]}, capture_output=True, text=True)
        self.assertEqual(r.returncode, 77)


if __name__ == "__main__":
    unittest.main()
