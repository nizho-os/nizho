#!/usr/bin/env python3
"""Test system/nizho-upgrade with a fake rpm-ostree and a fake bootc, offline and unprivileged.

    python3 -I scripts/test-nizho-upgrade.py

The fakes write their argument lists to a log file and print what a test puts next to them. Real bootc,
rpm-ostree, systemctl and notifications are never called, and nothing outside a temporary folder is written.
"""
import json
import os
import re
import signal
import subprocess
import sys
import tempfile
import time
import unittest
from pathlib import Path
from xml.etree import ElementTree as ET

ROOT = Path(__file__).resolve().parent.parent
SCRIPT = ROOT / "system" / "nizho-upgrade"
RPMOSTREE = """#!/bin/sh
printf '%s\\n' "rpm-ostree $*" >> "$FAKE_LOG"
if [ "$1" = status ]; then
  [ -e "$FAKE_DIR/status.json" ] || exit 1
  while IFS= read -r l; do printf '%s\\n' "$l"; done < "$FAKE_DIR/status.json"
  exit 0
fi
[ "$1" != cleanup ] || exit "${FAKE_CLEANUP:-0}"
exit "${FAKE_EXIT:-0}"
"""
BOOTC = """#!/bin/sh
printf '%s\\n' "bootc $*" >> "$FAKE_LOG"
if [ "$1" = status ]; then
  [ -e "$FAKE_DIR/bootc.json" ] || exit 1
  cat "$FAKE_DIR/bootc.json"
  exit 0
fi
if [ "$2" = --check ] && [ -e "$FAKE_DIR/check.txt" ]; then cat "$FAKE_DIR/check.txt"; fi
if [ "$1" = upgrade ] && [ "$2" != --check ]; then printf '%s' "$FAKE_SAYS"; fi
if [ "$1" = rollback ] && [ -e "$FAKE_DIR/state/record.json" ]; then cp "$FAKE_DIR/state/record.json" "$FAKE_DIR/record-at-rollback.json"; fi
exit "${FAKE_EXIT:-0}"
"""
OTHER = """#!/bin/sh
printf '%s\\n' "${0##*/} $*" >> "$FAKE_LOG"
exit "${FAKE_EXIT:-0}"
"""
# Starts the command after its options the way systemd does: in a session of its own, away from the caller.
SYSTEMD_RUN = """#!/bin/sh
printf '%s\\n' "systemd-run $*" >> "$FAKE_LOG"
[ -e "$FAKE_DIR/busy" ] && { echo "Failed to start transient service unit: Unit x.service was already loaded or has a fragment file." >&2; exit 1; }
while [ "${1#--}" != "$1" ]; do shift; done
unset PKEXEC_UID
setsid python3 -I "$@"
"""
OLD, NEW, NEWER = "sha256:" + "a" * 64, "sha256:" + "b" * 64, "sha256:" + "c" * 64


def image(digest, built="2026-12-21T03:00:00Z", version="44.2"):
    return {"image": {"imageDigest": digest, "version": version, "timestamp": built}}


def deployment(booted=False, staged=False, **fields):
    return {"booted": booted, "staged": staged, **fields}


class UpgradeTest(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.dir = Path(tmp.name)
        for name, body in (("rpm-ostree", RPMOSTREE), ("bootc", BOOTC), ("systemctl", OTHER), ("gdbus", OTHER),
                           ("systemd-run", SYSTEMD_RUN)):
            (self.dir / name).write_text(body)
            (self.dir / name).chmod(0o755)
        self.log = self.dir / "log"
        self.log.write_text("")

    def status(self, *deployments):
        (self.dir / "status.json").write_text(json.dumps({"deployments": list(deployments)}) + "\n")

    def environment(self, **extra):
        env = {"PATH": "/usr/bin:/bin", "NIZHO_UPGRADE_TEST": "1", "FAKE_LOG": str(self.log), "FAKE_DIR": str(self.dir),
               "NIZHO_UPGRADE_RPMOSTREE": str(self.dir / "rpm-ostree"), "NIZHO_UPGRADE_BOOTC": str(self.dir / "bootc"),
               "NIZHO_UPGRADE_SYSTEMD_RUN": str(self.dir / "systemd-run"),
               "NIZHO_UPGRADE_SYSTEMCTL": str(self.dir / "systemctl"), "NIZHO_UPGRADE_GDBUS": str(self.dir / "gdbus"),
               "NIZHO_UPGRADE_STATE": str(self.dir / "state"), "NIZHO_UPGRADE_BOOT_ID": str(self.dir / "boot_id"),
               "NIZHO_UPGRADE_PUBLISHED": str(self.dir / "published.json"),
               "XDG_STATE_HOME": str(self.dir / "home-state"), "HOME": str(self.dir)}
        env.update(extra)
        return env

    def run_helper(self, *args, **extra):
        return subprocess.run([sys.executable, "-I", str(SCRIPT), *args], env=self.environment(**extra),
                              capture_output=True, text=True, stdin=subprocess.DEVNULL)

    def runs(self):
        """What was run, without the status questions and the status refresh."""
        quiet = ("rpm-ostree status --json", "bootc status --json --format-version=1",
                 "systemctl start --no-block nizho-bootc-status.service")
        # The number of the pipe for bootc's progress is a new one each time.
        return [re.sub(r" --progress-fd=\d+$", "", l) for l in self.log.read_text().splitlines() if l not in quiet]

    def test_status_names_the_missing_parts_and_runs_nothing(self):
        file = self.dir / "left-out.tsv"
        for text, code, words in ((None, 1, "no list"), ("", 0, "Nothing is missing"),
                                  ("wheel\tThe format wheel\tRight-click a file.\terror: main.cpp:3\n", 0,
                                   "\nThe format wheel (wheel)\n  Right-click a file.\n  Reason: error: main.cpp:3\n")):
            if text is not None:
                file.write_text(text)
            done = self.run_helper("status", NIZHO_UPGRADE_LEFT_OUT=str(file))
            self.assertEqual((done.returncode, done.stderr), (code, ""))
            self.assertIn(words, done.stdout)
        self.assertFalse(self.log.exists() and self.log.read_text())

    def test_plain_system_uses_bootc(self):
        self.status(deployment(booted=True, **{"requested-packages": [], "requested-local-packages": []}))
        self.assertEqual(self.run_helper("upgrade", "--quiet").returncode, 0)
        self.assertEqual(self.runs(), ["bootc upgrade --quiet"])

    def test_check_with_bootc(self):
        self.status(deployment(booted=True))
        self.run_helper("check")
        self.assertEqual(self.runs(), ["bootc upgrade --check"])

    def test_booted_requested_packages_use_rpm_ostree(self):
        self.status(deployment(booted=True, **{"requested-packages": ["htop"]}))
        self.run_helper("upgrade", "--quiet")
        self.assertEqual(self.runs(), ["rpm-ostree upgrade"])

    def test_staged_requested_local_packages_use_rpm_ostree(self):
        self.status(deployment(booted=True), deployment(staged=True, **{"requested-local-packages": ["a-1-1.x86_64"]}))
        self.run_helper("upgrade")
        self.assertEqual(self.runs(), ["rpm-ostree upgrade"])

    def test_check_with_rpm_ostree(self):
        self.status(deployment(booted=True, **{"requested-packages": ["htop"]}))
        self.run_helper("check")
        self.assertEqual(self.runs(), ["rpm-ostree upgrade --check"])

    def test_a_rollback_deployment_that_is_not_booted_or_staged_does_not_count(self):
        self.status(deployment(booted=True), deployment(**{"requested-packages": ["htop"]}))
        self.run_helper("upgrade")
        self.assertEqual(self.runs(), ["bootc upgrade"])

    def test_unreadable_or_odd_status_falls_back_to_bootc(self):
        self.run_helper("upgrade")  # no status.json: the fake rpm-ostree exits 1
        (self.dir / "status.json").write_text("not json")
        self.run_helper("upgrade")
        (self.dir / "status.json").write_text(json.dumps({"deployments": "x"}) + "\n")
        self.run_helper("upgrade")
        (self.dir / "status.json").write_text("[]")
        self.run_helper("upgrade")
        self.assertEqual(self.runs(), ["bootc upgrade"] * 4)

    def test_missing_rpm_ostree_falls_back_to_bootc(self):
        self.run_helper("upgrade", NIZHO_UPGRADE_RPMOSTREE=str(self.dir / "nowhere"))
        self.assertEqual(self.runs(), ["bootc upgrade"])

    def test_the_exit_status_passes_through(self):
        self.status(deployment(booted=True))
        self.assertEqual(self.run_helper("upgrade", FAKE_EXIT="7").returncode, 7)
        self.status(deployment(booted=True, **{"requested-packages": ["x"]}))
        self.assertEqual(self.run_helper("upgrade", FAKE_EXIT="9").returncode, 9)

    def test_bad_arguments_exit_two(self):
        for args in ([], ["frobnicate"], ["upgrade", "extra"], ["check", "--quiet"], ["--help"]):
            self.assertEqual(self.run_helper(*args).returncode, 2, args)
        self.assertEqual(self.runs(), [])

    def test_the_signature_policy_is_not_touched(self):
        text = SCRIPT.read_text()
        for word in ("policy.json", "insecure", "--disable-verification", "skip-verification"):
            self.assertNotIn(word, text.split('"""', 2)[2], word)

    def test_the_containerfile_runs_it_from_the_update_timer(self):
        text = (ROOT / "Containerfile").read_text()
        self.assertIn("ExecStart=/usr/libexec/nizho-upgrade upgrade --quiet", text)
        self.assertNotIn("ExecStart=/usr/bin/bootc upgrade --quiet", text)
        self.assertIn("COPY system/nizho-upgrade /usr/libexec/nizho-upgrade", text)

    def test_the_updates_app_uses_it(self):
        text = (ROOT / "nizho-shell" / "nizho-update" / "src" / "operation.rs").read_text()
        self.assertIn('HELPER: &str = "/usr/libexec/nizho-upgrade"', text)
        self.assertIn('["pkexec", HELPER]', text)
        self.assertNotIn("sudo", text)
        self.assertNotIn("bootc upgrade", text.replace("//", "\n"))
        # Every line of the helper that the app reads is one the helper really prints.
        lines = re.findall(r'pub const [A-Z_]+: &str = "(nizho-upgrade: [^"]+)";', text)
        self.assertEqual(len(lines), 12, lines)
        for line in lines:
            self.assertIn('"' + line, SCRIPT.read_text(), line)

    def test_settings_shows_the_helper_for_going_back_and_not_plain_bootc(self):
        # `bootc rollback` is a switch, and it leaves the version to be downloaded again the same day.
        text = (ROOT / "nizho-shell/nizho-settings/src/more.rs").read_text()
        self.assertIn('command("Go back to the previous version, then restart", "sudo /usr/libexec/nizho-upgrade rollback")', text)
        self.assertNotIn('"sudo bootc rollback"', text)

    def test_only_checking_and_downloading_in_an_active_local_session_ask_no_password(self):
        seen = {}
        for action in ET.parse(ROOT / "system" / "polkit" / "org.nizho.update.policy").getroot().iter("action"):
            notes = {a.get("key").rsplit(".", 1)[1]: a.text for a in action.iter("annotate")}
            self.assertEqual(notes["path"], "/usr/libexec/nizho-upgrade")
            seen[notes["argv1"]] = [action.find(f"defaults/allow_{who}").text for who in ("any", "inactive", "active")]
        ask, free = ["auth_admin"] * 3, ["auth_admin", "auth_admin", "yes"]
        self.assertEqual(seen, {"check": free, "upgrade": free, "retry": ask, "rollback": ask, "again": ask})

    def test_what_asks_no_password_takes_nothing_from_its_caller(self):
        """`check` and `upgrade` run a fixed command whatever else is on the command line, in the environment,
        in the working folder or on standard input."""
        self.status(deployment(booted=True))
        for word in ("check", "upgrade"):
            for more in ("docker://evil/image:tag", "--image=x", "--tag=old", "--apply", "--from-downloaded", "/tmp/x", "--retry",
                         "rollback", "-", "--", ""):
                self.assertEqual(self.run_helper(word, more).returncode, 2, (word, more))
        self.assertEqual(self.runs(), [])
        self.run_helper("check", BOOTC_IMAGE="evil", http_proxy="http://evil", PYTHONPATH=str(self.dir))
        self.run_helper("upgrade", REGISTRY_AUTH_FILE="/tmp/x", CONTAINERS_POLICY="/tmp/x")
        self.assertEqual(self.runs(), ["bootc upgrade --check", "bootc upgrade"])
        text = SCRIPT.read_text()
        self.assertTrue(text.startswith("#!/usr/bin/python3 -I\n"))
        # Every variable it reads is behind the test switch, which root ignores, or used by `notice` only, or PKEXEC_UID,
        # which pkexec sets itself.
        self.assertIn('TESTING = os.environ.get("NIZHO_UPGRADE_TEST") == "1" and os.geteuid() != 0', text)
        work = text.split("\nif TESTING:\n", 1)[1].split("\n\n", 1)[1].split("\ndef seen_path", 1)[0]
        self.assertNotIn("environ", work)
        self.assertEqual(text.split("\ndef main", 1)[1].count("environ"), 1)
        self.assertIn('if "PKEXEC_UID" in os.environ:', text)

    def test_what_pkexec_starts_runs_in_a_service_and_passes_on_output_and_status(self):
        (self.dir / "bootc.json").write_text(json.dumps({"status": {"booted": image(NEW), "rollback": image(OLD)}}))
        self.status(deployment(booted=True))
        (self.dir / "check.txt").write_text("No changes in: docker://x \u00e4\n")
        for word in ("check", "upgrade", "retry", "rollback"):
            self.log.write_text("")
            result = self.run_helper(word, PKEXEC_UID="1000", FAKE_EXIT="7")
            self.assertEqual(result.returncode, 7, word)
            first, *work = self.runs()
            self.assertEqual(first, "systemd-run --quiet --pipe --wait --collect --service-type=exec "
                                    f"--unit=nizho-update-{word} {SCRIPT} {word}")
            self.assertEqual(len(work), 1, work)
            if word == "check":
                self.assertEqual(result.stdout, "No changes in: docker://x \u00e4\n")

    def test_a_second_one_is_refused_in_words_the_app_knows(self):
        (self.dir / "busy").touch()
        result = self.run_helper("upgrade", PKEXEC_UID="1000")
        self.assertEqual(result.returncode, 1)
        line = "nizho-upgrade: this is already running"
        self.assertIn(line, result.stdout)
        self.assertIn(f'"{line}"', (ROOT / "nizho-shell/nizho-update/src/operation.rs").read_text())
        self.assertEqual(len(self.runs()), 1, "bootc must not be started")

    def test_a_caller_that_stops_or_does_not_read_does_not_hold_up_the_work(self):
        """The fake bootc prints more than a pipe holds. Nobody reads it, and the process pkexec started is frozen
        or killed while bootc works."""
        self.status(deployment(booted=True))
        (self.dir / "bootc").write_text(
            '#!/bin/sh\n[ "$1" = upgrade ] || exit 1\ntouch "$FAKE_DIR/began"\nsleep 0.5\n'
            'head -c 300000 /dev/zero | tr "\\0" "x" | fold -w 99\ntouch "$FAKE_DIR/ended"\n')

        def wait_for(name):
            for _ in range(100):
                if (self.dir / name).exists():
                    return True
                time.sleep(0.1)
            return False

        for what in (None, signal.SIGSTOP, signal.SIGKILL):
            with self.subTest(signal=what):
                for name in ("began", "ended"):
                    (self.dir / name).unlink(missing_ok=True)
                caller = subprocess.Popen([sys.executable, "-I", str(SCRIPT), "upgrade"],
                                          env=self.environment(PKEXEC_UID="1000"), stdin=subprocess.DEVNULL,
                                          stdout=subprocess.PIPE, start_new_session=True)
                try:
                    self.assertTrue(wait_for("began"))
                    if what:
                        os.killpg(caller.pid, what)
                    self.assertTrue(wait_for("ended"), "bootc was held up by its caller")
                finally:
                    os.killpg(caller.pid, signal.SIGKILL)
                    caller.communicate()

    # What bootc 1.17.6 printed on a test computer on 26 December 2026.
    PRINTED = ("layers already present: 123; layers needed: 6 (510.7\u00a0MB)\n", "Deploying...", "done (29 seconds)\n",
               "Pruned images: 2 (layers: 6, objsize: 136.5\u00a0MB)\nQueued for next boot: ghcr.io/nizho-os/nizho:candidate\n")
    READY = "nizho-upgrade: downloaded, now getting it ready"

    @staticmethod
    def pulling(steps, total=6):
        return {"type": "ProgressBytes", "task": "pulling", "steps": steps, "stepsTotal": total, "subtasks": []}

    @staticmethod
    def step(task, *subtasks):
        return {"type": "ProgressSteps", "task": task, "subtasks": [{"subtask": s} for s in subtasks]}

    def told(self, *script, code=0):
        """Run `upgrade` with a bootc that does these things in turn: print a text, report an event as bootc's own
        source writes it (crates/lib/src/progress_jsonl.rs), or wait until the helper has said a line."""
        self.status(deployment(booted=True))
        (self.dir / "script.json").write_text(json.dumps([[type(s).__name__, s] for s in script]))
        (self.dir / "bootc").write_text(f"""#!{sys.executable} -I
import json, os, sys, time
if sys.argv[1] == "status":
    sys.exit(1)
fd = int(sys.argv[2].split("=")[1])
for kind, it in json.load(open(os.environ["FAKE_DIR"] + "/script.json")):
    if kind == "str":
        os.write(2, it.encode())
    elif kind == "dict":
        os.write(fd, (json.dumps(it) + "\\n").encode())
    elif kind == "tuple":
        os.write(fd, (it[0] * it[1] + "\\n").encode())
    else:
        time.sleep(it)
sys.exit({code})
""")
        result = self.run_helper("upgrade")
        self.assertEqual(result.returncode, code, result.stdout + result.stderr)
        return result.stdout

    def test_it_says_when_the_download_is_finished_and_the_rest_begins(self):
        layers, deploying, done, queued = self.PRINTED
        out = self.told({"type": "Start", "version": "0.1.0"}, layers, 0.3, self.pulling(1), self.pulling(6), self.step("importing", "importing"),
                        0.3, self.step("staging", "merging"), self.step("staging", "merging", "bound_images", "deploying"), deploying,
                        0.3, done, queued)
        self.assertEqual(out, layers + self.READY + "\n" + deploying + done + queued)
        self.assertIn(f'"{self.READY}"', (ROOT / "nizho-shell/nizho-update/src/operation.rs").read_text())

    def test_it_does_not_say_so_while_layers_are_missing(self):
        """bootc reports "importing" also when the download broke off, before it tries again or gives up."""
        out = self.told(self.PRINTED[0], self.pulling(1), self.pulling(4), self.step("importing", "importing"),
                        self.step("importing"), 0.2, "error: Pulling: connection reset\n", code=1)
        self.assertNotIn(self.READY, out)
        out = self.told(self.PRINTED[0], self.pulling(4), self.step("importing", "importing"), 0.2, self.pulling(2, 2),
                        self.step("importing", "importing"), 0.2, *self.PRINTED[1:])
        self.assertEqual(out.count(self.READY), 1)

    def test_a_version_that_is_already_here_is_said_to_be_getting_ready(self):
        out = self.told(self.step("staging", "merging"), self.step("staging", "merging", "bound_images"), 0.2,
                        self.step("staging", "merging", "bound_images", "deploying"), 0.2, *self.PRINTED[1:])
        self.assertEqual(out.count(self.READY), 1)

    def test_reports_it_cannot_read_are_ignored_and_do_not_hold_bootc_up(self):
        odd = [{"task": "pulling"}, {"task": "pulling", "steps": "6", "stepsTotal": None}, {"task": "staging", "subtasks": 3},
               {"x": "y" * 70000}, {"type": "ProgressBytes", "task": ["pulling"]}]
        out = self.told(*odd, *odd, self.PRINTED[3])
        self.assertEqual(out, self.PRINTED[3])

    def test_a_report_nested_too_deeply_does_not_end_the_reading(self):
        out = self.told(("[", 200000), self.pulling(6), self.step("importing", "importing"))
        self.assertEqual(out, self.READY + "\n")

    def test_a_bootc_that_does_not_know_the_report_still_updates(self):
        self.status(deployment(booted=True))
        (self.dir / "bootc").write_text("""#!/bin/sh
[ "$1" = status ] && exit 1
printf '%s\\n' "bootc $*" >> "$FAKE_LOG"
case "$*" in *progress-fd*) echo "error: unexpected argument '--progress-fd' found" >&2; exit 2;; esac
echo "Queued for next boot: x"
""")
        result = self.run_helper("upgrade")
        self.assertEqual(result.returncode, 0, result.stdout + result.stderr)
        self.assertIn("Queued for next boot: x", result.stdout)
        self.assertNotIn(self.READY, result.stdout)
        self.assertEqual(self.runs(), ["bootc upgrade", "bootc upgrade"])

    def test_the_quiet_run_and_rpm_ostree_are_started_as_before(self):
        self.status(deployment(booted=True))
        self.run_helper("upgrade", "--quiet")
        self.status(deployment(booted=True, **{"requested-packages": ["htop"]}))
        self.run_helper("upgrade")
        self.assertNotIn("progress-fd", self.log.read_text())

    def test_a_careless_umask_does_not_reach_the_update_tool(self):
        self.status(deployment(booted=True))
        tool = self.dir / "bootc"
        tool.write_text('#!/bin/sh\numask > "$FAKE_DIR/umask"\n')
        old = os.umask(0)
        try:
            self.run_helper("upgrade")
        finally:
            os.umask(old)
        self.assertEqual(int((self.dir / "umask").read_text(), 8), 0o022)


class FailedUpdateTest(unittest.TestCase):
    """A version that did not start: noted before the restart, held afterwards, told once."""

    environment = UpgradeTest.environment
    setUp, run_helper, runs = UpgradeTest.setUp, UpgradeTest.run_helper, UpgradeTest.runs

    def bootc(self, booted, staged=None, rollback=None, cached=None, queued=False):
        """`queued`: the other version is the one that starts by itself, as after a choice in the start menu."""
        status = {"booted": image(booted), "staged": None, "rollback": None, "rollbackQueued": queued}
        if cached:
            status["booted"]["cachedUpdate"] = {"imageDigest": cached}
        if staged:
            status["staged"] = image(staged)
        if rollback:
            status["rollback"] = image(rollback)
        (self.dir / "bootc.json").write_text(json.dumps({"status": status}))

    def start(self, boot):
        (self.dir / "boot_id").write_text(boot + "\n")

    def record(self):
        try:
            return json.loads((self.dir / "state" / "record.json").read_text())
        except FileNotFoundError:
            return {}

    def offer(self, digest):
        (self.dir / "check.txt").write_text(f"Update available for: docker://x\n  Version: 44.3\n  Digest: {digest}\n")

    def fail_update(self):
        """OLD stages NEW, restarts, a check fails there, and it ends up on OLD again with NEW as the rollback."""
        self.start("one")
        self.bootc(OLD, staged=NEW)
        self.assertEqual(self.run_helper("record").returncode, 0)
        self.assertEqual(self.record()["pending"]["digest"], NEW)
        self.start("two")
        self.bootc(NEW, rollback=OLD)
        self.run_helper("record")
        self.assertEqual(self.run_helper("record-bad").returncode, 0)       # greenboot's red script
        self.assertNotIn("failed", self.record())
        self.start("three")
        self.bootc(OLD, rollback=NEW)
        self.run_helper("record")
        self.log.write_text("")

    def cut_off(self, stage="one", back="two"):
        """The same without a failed check: switched off three times at the PIN, or the older line was chosen."""
        self.start(stage)
        self.bootc(OLD, staged=NEW)
        self.run_helper("record")
        self.start(back)
        self.bootc(OLD, rollback=NEW)
        self.run_helper("record")
        self.log.write_text("")

    def test_the_status_unit_records_from_the_published_file_without_asking_bootc(self):
        self.start("one")
        (self.dir / "published.json").write_text(json.dumps({"status": {"booted": image(OLD), "staged": image(NEW)}}))
        self.assertEqual(self.run_helper("record", "--published").returncode, 0)
        self.assertEqual(self.record()["pending"]["digest"], NEW)
        self.assertFalse(self.log.exists() and "bootc" in self.log.read_text())

    def test_without_a_published_file_nothing_is_recorded_or_asked(self):
        self.bootc(OLD, staged=NEW)
        self.assertEqual(self.run_helper("record", "--published").returncode, 0)
        self.assertEqual(self.record(), {})
        self.assertFalse(self.log.exists() and "bootc" in self.log.read_text())
        unit = (ROOT / "system" / "systemd" / "nizho-bootc-status.service").read_text()
        self.assertIn("ExecStartPost=-/usr/libexec/nizho-upgrade record --published\n", unit)
        self.assertEqual(self.run_helper("check", "--published").returncode, 2)

    def test_a_version_that_did_not_start_is_marked_with_its_date(self):
        self.fail_update()
        self.assertEqual(self.record(), {"failed": {"digest": NEW, "version": "44.2", "built": "2026-12-21T03:00:00Z", "noticed": "three",
                                                    "check_failed": True}})
        self.assertEqual(oct((self.dir / "state" / "record.json").stat().st_mode & 0o777), "0o644")

    def test_a_version_chosen_by_hand_is_noted_at_the_shutdown(self):
        # `bootc switch --apply` restarts at once, and the status service does not see a change while it runs itself.
        # So the last chance to note what waits is the shutdown, after GRUB's counter is ready for it.
        unit = (ROOT / "system/systemd/greenboot-set-rollback-trigger.service.d/10-nizho-stop-at-shutdown.conf").read_text()
        self.assertEqual([l for l in unit.splitlines() if l.startswith("ExecStop=")],
                         ["ExecStop=/usr/libexec/nizho-arm-boot-counter",
                          "ExecStop=-/usr/bin/timeout -k 5 15 /usr/libexec/nizho-upgrade record"])
        self.assertIn("After=var.mount\n", unit)       # the record is in /var
        self.assertNotIn("Requires", unit)
        self.start("one")
        self.bootc(OLD)
        self.run_helper("record")
        self.assertEqual(self.record(), {})
        self.bootc(OLD, staged=NEW)
        self.assertEqual(self.run_helper("record").returncode, 0)       # what the shutdown runs
        self.start("two")
        self.bootc(OLD, rollback=NEW)
        self.run_helper("record")
        self.assertEqual(self.record()["again"]["digest"], NEW)

    def test_a_start_that_was_cut_off_does_not_hold_the_version_back(self):
        # GRUB counts starts before the disk PIN, so an empty battery looks like a broken version. It can be a security update.
        self.cut_off()
        self.offer(NEW)
        self.assertNotIn("held", self.run_helper("check").stdout)
        self.log.write_text("")
        self.assertNotIn("held", self.run_helper("upgrade", "--quiet").stdout)
        self.assertEqual(self.runs(), ["bootc upgrade --quiet"])
        self.assertNotIn("failed", self.record())

    def test_a_second_unfinished_start_holds_the_version(self):
        self.cut_off()
        self.cut_off("three", "four")
        self.assertEqual(self.record(), {"failed": {"digest": NEW, "version": "44.2", "built": "2026-12-21T03:00:00Z", "noticed": "four"}})
        self.offer(NEW)
        self.assertIn("held the version", self.run_helper("upgrade", "--quiet").stdout)

    def test_a_good_second_try_clears_everything(self):
        self.cut_off()
        self.start("three")
        self.bootc(OLD, staged=NEW)
        self.run_helper("record")
        self.start("four")
        self.bootc(NEW, rollback=OLD)
        self.run_helper("record")
        self.run_helper("record-good")
        self.assertEqual(self.record(), {})

    def test_a_cut_off_newer_version_gets_its_own_second_try(self):
        for before in (self.fail_update, self.cut_off):
            with self.subTest(before=before.__name__):
                before()
                self.start("five")
                self.bootc(OLD, staged=NEWER)
                self.run_helper("record")
                self.start("six")
                self.bootc(OLD, rollback=NEWER)
                self.run_helper("record")
                self.assertEqual((list(self.record()), self.record()["again"]["digest"]), (["again"], NEWER))

    def test_choosing_a_cut_off_version_in_updates_is_its_second_try(self):
        self.cut_off()
        self.run_helper("rollback")
        self.start("three")
        self.run_helper("record")
        self.assertEqual((self.record()["failed"]["digest"], self.record()["failed"]["noticed"]), (NEW, "three"))

    def test_after_a_retry_there_is_no_second_try_by_itself(self):
        self.fail_update()
        self.run_helper("retry")
        self.cut_off("four", "five")
        self.assertEqual((self.record()["failed"]["digest"], self.record()["failed"]["noticed"]), (NEW, "five"))

    def test_a_failed_check_is_noted_only_for_the_version_on_trial(self):
        self.start("one")
        self.bootc(OLD)
        self.run_helper("record-bad")
        self.assertEqual(self.record(), {})
        self.bootc(OLD, staged=NEW)
        self.run_helper("record")
        self.run_helper("record-bad")       # on OLD, while NEW only waits
        self.assertNotIn("check_failed", self.record()["pending"])

    def test_a_check_that_failed_once_and_then_passed_leaves_nothing(self):
        self.start("one")
        self.bootc(OLD, staged=NEW)
        self.run_helper("record")
        self.start("two")
        self.bootc(NEW, rollback=OLD)
        self.run_helper("record-bad")
        self.assertIs(self.record()["pending"]["check_failed"], True)
        self.start("three")
        self.run_helper("record-good")
        self.assertEqual(self.record(), {})

    def test_greenboot_notes_a_failed_check_and_is_never_held_up_by_it(self):
        script = ROOT / "system/greenboot/red.d/20_nizho_update_bad.sh"
        lines = [l for l in script.read_text().splitlines() if l and not l.startswith("#")]
        self.assertEqual(lines, ["/usr/bin/timeout -k 5 15 /usr/libexec/nizho-upgrade record-bad || true"])
        self.assertTrue(os.access(script, os.X_OK))
        text = (ROOT / "Containerfile").read_text()
        self.assertIn("COPY system/greenboot/red.d/ /usr/lib/greenboot/red.d/\n", text)
        self.assertIn(" /usr/lib/greenboot/red.d/2?_nizho_*.sh", text)

    def test_a_cut_off_start_is_told_as_what_it_is(self):
        self.cut_off()
        self.run_helper("notice")
        self.run_helper("notice")
        self.assertEqual(self.told(), 1)
        self.assertIn("The version built on 21 December 2026 did not finish starting. It is downloaded once more if it is "
                      "still the newest version.", self.log.read_text())
        self.cut_off("three", "four")
        self.run_helper("notice")
        self.assertEqual(self.told(), 1)        # the log is new: this is the second and last time
        self.assertIn("It will not be downloaded again unless you ask for it in Updates.", self.log.read_text())

    def test_the_same_image_is_not_downloaded_again(self):
        self.fail_update()
        self.offer(NEW)
        result = self.run_helper("upgrade", "--quiet")
        self.assertEqual(result.returncode, 0)
        self.assertIn("held the version that did not finish starting", result.stdout)
        self.assertEqual(self.runs(), ["bootc upgrade --check"])

    def test_check_says_when_only_the_failed_version_is_offered(self):
        self.fail_update()
        self.offer(NEW)
        self.assertIn("held the version", self.run_helper("check").stdout)
        self.offer(NEWER)
        self.assertNotIn("held the version", self.run_helper("check").stdout)

    def test_the_cached_update_is_used_when_the_check_names_no_digest(self):
        self.fail_update()
        self.bootc(OLD, rollback=NEW, cached=NEW)
        self.run_helper("upgrade")
        self.assertNotIn("bootc upgrade", self.runs())

    def test_a_newer_image_downloads(self):
        self.fail_update()
        self.offer(NEWER)
        self.run_helper("upgrade", "--quiet")
        self.assertEqual(self.runs(), ["bootc upgrade --check", "bootc upgrade --quiet"])

    def test_nothing_is_downloaded_while_it_is_not_known_what_is_offered(self):
        """With the network cut during the check, the held version must not come in without `retry`. The timer runs
        the same words, gets an error, and downloads at its next run once the check works again."""
        self.fail_update()
        unknown = ("could not find out which version is offered", "Nothing was downloaded")
        for args in (["upgrade", "--quiet"], ["upgrade"]):
            self.log.write_text("")
            result = self.run_helper(*args, FAKE_EXIT="1")
            self.assertEqual(result.returncode, 1, "a success would be stamped as a finished download")
            for words in unknown:
                self.assertIn(words, result.stdout)
            self.assertEqual(self.runs(), ["bootc upgrade --check"])
            self.assertEqual(self.record()["failed"]["digest"], NEW, "still held")
        self.offer(NEWER)
        self.log.write_text("")
        result = self.run_helper("upgrade", FAKE_EXIT="1")
        self.assertEqual((result.returncode, self.runs()), (1, ["bootc upgrade --check"]), "a check that ended badly does not count")
        self.assertIn(NEWER, result.stdout, "what the check said is passed on")
        (self.dir / "check.txt").write_text("something new\n")
        self.log.write_text("")
        self.assertEqual(self.run_helper("upgrade").returncode, 1)
        self.assertEqual(self.runs(), ["bootc upgrade --check"])
        self.offer(NEWER)
        self.log.write_text("")
        self.assertEqual(self.run_helper("upgrade", "--quiet").returncode, 0)
        self.assertEqual(self.runs(), ["bootc upgrade --check", "bootc upgrade --quiet"])

    def test_an_offer_that_is_on_the_computer_already_is_not_used_while_one_is_held(self):
        """bootc says "No changes in" and no digest for an image it has, and it still has the failed one."""
        self.fail_update()
        (self.dir / "check.txt").write_text("No changes in: docker://x\n")
        result = self.run_helper("upgrade")
        self.assertEqual((result.returncode, result.stdout), (0, "No changes in: docker://x\n"))
        self.assertEqual(self.runs(), ["bootc upgrade --check"])

    def test_a_retry_that_failed_leaves_it_held(self):
        self.fail_update()
        self.assertEqual(self.run_helper("retry", FAKE_EXIT="1").returncode, 1)
        self.assertEqual(self.record()["failed"]["digest"], NEW)

    def test_retry_downloads_the_failed_one_and_forgets_it(self):
        self.fail_update()
        self.offer(NEW)
        self.run_helper("retry")
        self.assertEqual(self.runs(), ["bootc upgrade"])
        self.assertNotIn("failed", self.record())

    def test_a_good_start_clears_the_watch(self):
        self.start("one")
        self.bootc(OLD, staged=NEW)
        self.run_helper("record")
        self.start("two")
        self.bootc(NEW, rollback=OLD)
        self.run_helper("record-good")
        self.assertEqual(self.record(), {})
        # Going back later, by any route, is not a failed update.
        self.start("three")
        self.bootc(OLD, rollback=NEW)
        self.run_helper("record")
        self.assertEqual(self.record(), {})

    def test_a_look_at_the_failed_version_from_the_start_menu_does_not_free_it(self):
        # Nizho's checks fail only while greenboot has a version to go back to. Without one, as here, a version whose
        # sign-in screen is broken passes them too. The next update check would then install it again.
        self.fail_update()
        self.start("four")
        self.bootc(NEW, rollback=OLD, queued=True)
        self.run_helper("record")
        self.run_helper("record-good")
        self.assertEqual(self.record()["failed"]["digest"], NEW)
        self.start("five")
        self.bootc(OLD, rollback=NEW)
        self.run_helper("record")
        self.offer(NEW)
        self.log.write_text("")
        self.assertIn("held the version", self.run_helper("upgrade", "--quiet").stdout)
        self.assertEqual(self.runs(), ["bootc upgrade --check"])

    def test_the_failed_version_is_free_again_when_it_is_the_one_in_use(self):
        self.fail_update()
        self.start("four")
        self.bootc(NEW, rollback=OLD)       # `bootc rollback` by hand: it starts by itself, and passed the checks
        self.run_helper("record-good")
        self.assertEqual(self.record(), {})

    def test_choosing_the_failed_version_in_updates_is_a_new_try(self):
        for starts in (True, False):
            with self.subTest(starts=starts):
                self.fail_update()
                self.assertEqual(self.run_helper("rollback").returncode, 0)     # on OLD: NEW is the other version
                self.assertEqual(self.record()["pending"]["digest"], NEW)
                self.start("four")
                self.bootc(*((NEW, None, OLD) if starts else (OLD, None, NEW)))
                self.run_helper("record")
                if starts:
                    self.run_helper("record-good")
                    self.assertEqual(self.record(), {})
                else:
                    self.assertEqual(self.record(), {"failed": {"digest": NEW, "version": "44.2", "built": "2026-12-21T03:00:00Z", "noticed": "four",
                                                                "check_failed": True}})

    def test_undoing_that_choice_is_not_a_failure(self):
        self.fail_update()
        self.run_helper("rollback")
        self.bootc(OLD, rollback=NEW, queued=True)
        self.run_helper("rollback")
        self.assertNotIn("pending", self.record())
        self.start("four")
        self.bootc(OLD, rollback=NEW)
        self.run_helper("record")
        self.assertEqual(self.record()["failed"]["noticed"], "three")

    def test_going_back_on_purpose_is_not_a_failure(self):
        self.start("one")
        self.bootc(OLD, staged=NEW)
        self.run_helper("record")
        self.start("two")
        self.bootc(NEW, rollback=OLD)
        self.log.write_text("")
        self.assertEqual(self.run_helper("rollback").returncode, 0)
        self.assertEqual(self.runs(), ["bootc rollback"])
        self.start("three")
        self.bootc(OLD, rollback=NEW)
        self.run_helper("record")
        self.assertEqual(self.record(), {})

    def lose_update(self):
        """NEW waited for the restart, and after it OLD still runs and NEW is not the other version either."""
        self.start("one")
        self.bootc(OLD, staged=NEW, rollback=NEWER)
        self.run_helper("record")
        self.start("two")
        self.bootc(OLD, rollback=NEWER)
        self.run_helper("record")

    def test_an_update_that_was_never_applied_is_lost_and_not_a_failure(self):
        self.lose_update()
        self.assertEqual({key: (one["digest"], one["over"]) for key, one in self.record().items()}, {"lost": (NEW, OLD)})
        self.run_helper("record-good")                       # this start was fine, but the update is still missing
        self.assertEqual(sorted(self.record()), ["lost"])
        self.start("three")
        self.run_helper("record")
        self.assertEqual(sorted(self.record()), ["lost"])
        self.bootc(OLD, staged=NEW, rollback=NEWER)          # downloaded again
        self.run_helper("record")
        self.assertEqual(sorted(self.record()), ["pending"])
        self.start("four")
        self.bootc(NEW, rollback=OLD)
        self.run_helper("record")
        self.run_helper("record-good")
        self.assertEqual(self.record(), {})

    def test_an_update_is_lost_only_when_the_record_proves_it(self):
        def restart(**after):
            self.start("two")
            self.bootc(**after)
            self.run_helper("record")
            self.assertNotIn("lost", self.record(), after)
        # Removed before the restart, or set to wait.
        for left in ({}, {"staged": {**image(NEW), "downloadOnly": True}}):
            self.start("one")
            self.bootc(OLD, staged=NEW)
            self.run_helper("record")
            (self.dir / "bootc.json").write_text(json.dumps({"status": {"booted": image(OLD), **left}}))
            self.run_helper("record")
            self.assertNotIn("lost", self.record())
            restart(booted=OLD)
        # Another version than the one from before runs, or the update is there and did not finish starting.
        for after in ({"booted": NEWER}, {"booted": OLD, "rollback": NEW}):
            self.start("one")
            self.bootc(OLD, staged=NEW)
            self.run_helper("record")
            restart(**after)
        # A record from before this was noted.
        (self.dir / "state/record.json").write_text(json.dumps({"pending": {"digest": NEW, "boot_id": "one"}}))
        restart(booted=OLD)

    def test_a_download_that_worked_ends_the_note_about_a_lost_one(self):
        self.lose_update()
        self.assertEqual(self.run_helper("upgrade", FAKE_EXIT="1").returncode, 1)
        self.assertEqual(sorted(self.record()), ["lost"])
        self.run_helper("upgrade", "--quiet")                # `latest` was put back to the one in use: nothing to take
        self.assertEqual(self.record(), {})

    def test_the_same_start_never_marks_a_failure(self):
        self.start("one")
        self.bootc(OLD, staged=NEW)
        self.run_helper("record")
        self.bootc(OLD, rollback=NEW)
        self.run_helper("record")
        self.assertEqual(self.record()["pending"]["digest"], NEW)

    def test_a_download_that_will_not_apply_is_not_watched(self):
        self.start("one")
        (self.dir / "bootc.json").write_text(json.dumps(
            {"status": {"booted": image(OLD), "staged": dict(image(NEW), downloadOnly=True)}}))
        self.run_helper("record")
        self.assertEqual(self.record(), {})

    def test_a_damaged_record_or_status_changes_nothing(self):
        (self.dir / "state").mkdir()
        (self.dir / "state" / "record.json").write_text("not json")
        self.assertEqual(self.run_helper("record").returncode, 0)
        self.assertEqual((self.dir / "state" / "record.json").read_text(), "not json")
        self.run_helper("upgrade", "--quiet")
        self.assertEqual(self.runs(), ["bootc upgrade --quiet"])

    def test_the_record_is_on_the_disk_before_it_replaces_the_old_one(self):
        # Without this a power cut can leave an empty record, and the version that failed is downloaded again.
        code = """
import os, runpy, sys
seen = []
sync, replace = os.fsync, os.replace
def fsync(fd): seen.append(("fsync", os.fstat(fd).st_size)); sync(fd)
def moved(a, b): seen.append(("replace", os.path.getsize(a))); replace(a, b)
os.fsync, os.replace = fsync, moved
module = runpy.run_path(sys.argv[1])
module["save_record"]({"failed": {"digest": "sha256:1"}})
print(seen)
"""
        env = {"NIZHO_UPGRADE_TEST": "1", "NIZHO_UPGRADE_STATE": str(self.dir / "state"), "PATH": "/usr/bin:/bin"}
        result = subprocess.run([sys.executable, "-I", "-c", code, str(SCRIPT)], env=env, capture_output=True, text=True)
        size = (self.dir / "state/record.json").stat().st_size
        self.assertEqual(result.stdout.strip(), str([("fsync", size), ("replace", size)]), result.stderr)

    def test_a_damaged_record_never_stops_a_download(self):
        (self.dir / "state").mkdir()
        self.bootc(OLD)         # the check names no image, and neither does bootc's memory
        for text in ('{"failed": {"version": "1"}}', '{"failed": {"digest": null}}', '{"failed": {"digest": ["x"]}}',
                     '{"pending": {"digest": 5}, "failed": {"digest": 5}}',
                     '{"failed": ' + "[" * 200000 + "]" * 200000 + "}", '{"failed": {"digest": "' + "x" * 200000 + '"}}'):
            with self.subTest(text=text[:40]):
                (self.dir / "state/record.json").write_text(text)
                self.log.write_text("")
                result = self.run_helper("upgrade", "--quiet")
                self.assertEqual((result.returncode, result.stderr), (0, ""))
                self.assertIn("bootc upgrade --quiet", self.runs())
                self.assertNotIn("held", result.stdout)

    def test_the_user_is_told_once_with_the_date(self):
        self.fail_update()
        self.assertEqual(self.run_helper("notice").returncode, 0)
        self.run_helper("notice")
        sent = [l for l in self.runs() if l.startswith("gdbus ")]
        self.assertEqual(len(sent), 1, sent)
        self.assertIn(" nizho-update Nizho went back to the version it had before The version built on 21 December 2026 did not finish "
                      "starting. It will not be downloaded again unless you ask for it in Updates. If you changed your sign-in "
                      "password after the update, the old one is valid again. [] {} 0", sent[0])

    def test_nothing_is_said_while_the_failed_version_runs(self):
        # Chosen in the start menu before anyone was told: "went back" would not be true at this moment.
        self.fail_update()
        published = self.dir / "published.json"
        published.write_text(json.dumps({"status": {"booted": image(NEW)}}))
        self.run_helper("notice")
        self.assertEqual(self.told(), 0)
        published.write_text(json.dumps({"status": {"booted": image(OLD)}}))
        self.run_helper("notice")
        self.assertEqual(self.told(), 1)

    def told(self):
        return len([l for l in self.log.read_text().splitlines() if l.startswith("gdbus ")])

    def test_the_user_is_told_again_when_the_same_version_fails_again(self):
        # "Try that version again": it did not start the second time either. Saying nothing would look like it had worked.
        self.fail_update()
        self.run_helper("notice")
        self.assertEqual(self.told(), 1)
        self.run_helper("retry")
        self.start("three")
        self.bootc(OLD, staged=NEW)
        self.run_helper("record")
        self.start("four")
        self.bootc(OLD, rollback=NEW)
        self.run_helper("record")
        self.run_helper("record")
        self.run_helper("notice")
        self.run_helper("notice")
        self.assertEqual(self.told(), 2)

    def test_a_failure_noted_by_an_older_nizho_is_told_once(self):
        # Its record has no start, and its "seen" file holds only the image.
        (self.dir / "state").mkdir()
        (self.dir / "state/record.json").write_text(json.dumps({"failed": {"digest": NEW, "version": "44.2", "built": None}}))
        seen = self.dir / "home-state/nizho/update-failed-seen"
        seen.parent.mkdir(parents=True)
        seen.write_text(NEW + "\n")
        self.run_helper("notice")
        self.assertEqual(self.told(), 0)

    def test_nizho_says_only_that_the_start_was_not_finished(self):
        # True after a crash, after a power cut and after a choice in the start menu. "Properly" would blame the version.
        for path in ("system/nizho-upgrade", "system/autostart/nizho-update-notice.desktop",
                     "nizho-shell/nizho-update/src/main.rs", "nizho-shell/nizho-update/src/operation.rs",
                     "nizho-shell/nizho-update/src/status.rs", "nizho-shell/nizho-settings/src/overview.rs",
                     "nizho-shell/nizho-settings/src/health.rs", "system/polkit/org.nizho.update.policy",
                     "docs/FEATURES.md", "docs/HARDENING.md"):
            self.assertNotIn("not start properly", (ROOT / path).read_text(), path)
        held = SCRIPT.read_text().split('HELD = "')[1].split('"')[0]
        self.assertIn(f'HELD: &str = "{held}"', (ROOT / "nizho-shell/nizho-update/src/operation.rs").read_text())

    def test_every_place_that_tells_of_going_back_names_the_password(self):
        # Each version keeps its own /etc, and with it the password it had.
        said = "If you changed your sign-in password after the update, the old one is valid again."
        for path in ("nizho-shell/nizho-update/src/main.rs", "nizho-shell/nizho-dashboard/src/ui.rs",
                     "nizho-shell/nizho-settings/src/health.rs"):
            words = re.sub(r"\\\n\s*", "", (ROOT / path).read_text())   # a Rust string goes on after a backslash
            self.assertEqual(words.count(said), 1, path)
        self.assertIn("the old one is valid again after going back.", (ROOT / "docs/RECOVERY.md").read_text())
        self.fail_update()
        self.run_helper("notice")
        self.start("two")
        (self.dir / "state/record.json").write_text(json.dumps({"again": {"digest": NEW, "version": "44.2", "built": None}}))
        self.run_helper("notice")
        sent = [l for l in self.runs() if l.startswith("gdbus ")]
        self.assertEqual([l.count(said) for l in sent], [1, 1], sent)

    def test_nothing_is_said_without_a_failure(self):
        self.run_helper("notice")
        self.assertEqual(self.runs(), [])

    def test_a_notice_that_could_not_be_shown_is_tried_again(self):
        self.fail_update()
        self.run_helper("notice", FAKE_EXIT="1")
        self.run_helper("notice")
        self.assertEqual(len([l for l in self.runs() if l.startswith("gdbus ")]), 2)

    def test_retry_belongs_to_upgrade_only(self):
        for args in (["check", "--quiet"], ["rollback", "--quiet"], ["retry", "--quiet"], ["upgrade", "--retry"]):
            self.assertEqual(self.run_helper(*args).returncode, 2, args)
        self.assertEqual(self.runs(), [])


class WentBackTest(unittest.TestCase):
    """A version the person went back from: held back until a newer one comes, in the same record, never for ever."""

    environment = UpgradeTest.environment
    setUp, run_helper, runs = UpgradeTest.setUp, UpgradeTest.run_helper, UpgradeTest.runs
    start, record, offer = FailedUpdateTest.start, FailedUpdateTest.record, FailedUpdateTest.offer
    BUILT = {OLD: "2026-12-14T03:00:00Z", NEW: "2026-12-21T03:00:00Z", NEWER: "2026-12-28T03:00:00Z"}

    def bootc(self, booted, staged=None, rollback=None, queued=False):
        """`queued`: the version that is not running is the one that starts by itself."""
        one = lambda digest: image(digest, self.BUILT[digest]) if digest else None
        status = {"booted": one(booted), "staged": one(staged), "rollback": one(rollback), "rollbackQueued": queued}
        (self.dir / "bootc.json").write_text(json.dumps({"status": status}))

    def go_back(self):
        """NEW runs. The person chooses the previous version in Updates and restarts: OLD runs, NEW is the other one."""
        self.start("one")
        self.bootc(NEW, rollback=OLD)
        result = self.run_helper("rollback")
        self.assertEqual(result.returncode, 0, result.stderr)
        self.start("two")
        self.bootc(OLD, rollback=NEW)
        self.run_helper("record")
        self.log.write_text("")
        return result

    def test_the_version_that_was_left_is_not_downloaded_again(self):
        said = self.go_back().stdout
        self.assertIn("nizho-upgrade: held back the version you went back from, until a newer one comes", said)
        left = self.record()["left"]
        self.assertEqual({k: left[k] for k in ("digest", "version", "built")},
                         {"digest": NEW, "version": "44.2", "built": self.BUILT[NEW]})
        self.assertRegex(left["since"], r"^20\d\d-\d\d-\d\dT\d\d:\d\d:\d\dZ$")
        self.offer(NEW)
        result = self.run_helper("upgrade", "--quiet")
        self.assertEqual(result.returncode, 0)
        self.assertIn("nizho-upgrade: held the version you went back from", result.stdout)
        self.assertEqual(self.runs(), ["bootc upgrade --check"])
        self.assertIn("held the version you went back from", self.run_helper("check").stdout)

    def test_the_version_started_from_the_start_menu_can_be_kept(self):
        # After a bad update: "Previous version" in the start menu. bootc then calls the newer one the rollback, and
        # says it is queued. One more `bootc rollback` puts the running one first.
        self.start("one")
        self.bootc(OLD, rollback=NEW, queued=True)
        self.run_helper("record")
        self.assertEqual(self.record(), {})                 # a look from the start menu holds nothing
        result = self.run_helper("rollback")
        self.assertEqual(self.runs(), ["bootc rollback"])
        self.assertIn("nizho-upgrade: the version in use starts from now on", result.stdout)
        self.assertEqual(self.record()["left"]["digest"], NEW)
        self.bootc(OLD, rollback=NEW)
        self.offer(NEW)
        self.log.write_text("")
        self.run_helper("upgrade", "--quiet")
        self.assertEqual(self.runs(), ["bootc upgrade --check"])
        # The same command once more must not bring the newer one back.
        result = self.run_helper("rollback")
        self.assertIn("nothing was changed. The version in use is the earlier one", result.stdout)
        self.assertEqual((result.returncode, self.runs()), (0, ["bootc upgrade --check"]))

    def test_a_newer_version_downloads_and_ends_the_hold_once_it_started(self):
        self.go_back()
        self.offer(NEWER)
        self.bootc(OLD, staged=NEWER, rollback=NEW)         # what the status says after the download
        result = self.run_helper("upgrade", "--quiet")
        self.assertEqual(self.runs(), ["bootc upgrade --check", "bootc upgrade --quiet"])
        self.assertNotIn("held", result.stdout)
        self.assertEqual(self.record()["left"]["digest"], NEW)      # still there, so the apps can say it was skipped
        self.start("three")
        self.bootc(NEWER, rollback=OLD)
        self.run_helper("record")
        self.run_helper("record-good")
        self.assertEqual(self.record(), {})

    def test_the_same_version_under_another_digest_counts_as_a_newer_one(self):
        self.go_back()
        self.offer("sha256:" + "d" * 64)
        self.run_helper("upgrade", "--quiet")
        self.assertIn("bootc upgrade --quiet", self.runs())

    def test_using_it_again_ends_the_hold(self):
        self.go_back()
        result = self.run_helper("again")                    # on OLD: NEW is the other version on this computer
        self.assertIn("nizho-upgrade: the version you went back from starts after the next restart", result.stdout)
        self.assertEqual((self.runs(), self.record()), (["bootc rollback"], {}))
        self.go_back()
        self.bootc(OLD)                                      # NEW is no longer on this computer
        self.assertEqual(self.run_helper("again").returncode, 0)
        self.assertEqual(self.runs(), ["bootc upgrade"])
        self.assertEqual(self.record(), {})

    def test_again_before_the_restart_keeps_the_version_in_use(self):
        self.start("one")
        self.bootc(NEW, rollback=OLD)
        self.run_helper("rollback")
        self.bootc(NEW, rollback=OLD, queued=True)
        self.log.write_text("")
        result = self.run_helper("again")
        self.assertIn("the version in use starts from now on", result.stdout)
        self.assertEqual((self.runs(), self.record()), (["bootc rollback"], {}))

    def test_again_without_a_left_version_changes_nothing(self):
        self.start("one")
        for running, other, queued in ((NEW, OLD, False), (OLD, NEW, True)):
            self.bootc(running, rollback=other, queued=queued)
            result = self.run_helper("again")
            self.assertIn("nothing was changed. No version you went back from is held back.", result.stdout)
        self.assertEqual((result.returncode, self.runs(), self.record()), (0, [], {}))
        self.assertEqual(self.run_helper("again", "--quiet").returncode, 2)

    def test_again_gives_a_version_that_did_not_start_a_new_try_when_it_is_still_here(self):
        self.start("one")
        self.bootc(OLD, staged=NEW)
        self.run_helper("record")
        self.start("two")
        self.bootc(NEW, rollback=OLD)
        self.run_helper("record")
        self.run_helper("record-bad")
        self.start("three")
        self.bootc(OLD, rollback=NEW)
        self.run_helper("record")
        self.assertEqual(self.record()["failed"]["digest"], NEW)
        self.log.write_text("")
        self.assertIn("nothing was changed", self.run_helper("rollback").stdout)     # going back never brings it
        self.assertEqual(self.runs(), [])
        result = self.run_helper("again")
        self.assertIn("the version that did not finish starting starts after the next restart", result.stdout)
        self.assertEqual(self.runs(), ["bootc rollback"])
        self.assertEqual(self.record()["pending"]["digest"], NEW)

    def test_going_back_twice_does_not_undo_itself(self):
        # `bootc rollback` is a switch. Typed after the button was pressed, it would start the broken version again.
        self.start("one")
        self.bootc(NEW, rollback=OLD)
        self.run_helper("rollback")
        self.assertEqual(self.record()["left"]["digest"], NEW)
        self.bootc(NEW, rollback=OLD, queued=True)
        result = self.run_helper("rollback")
        self.assertIn("nizho-upgrade: nothing was changed. The previous version already starts after the next restart.", result.stdout)
        self.assertEqual((result.returncode, self.runs()), (0, ["bootc rollback"]))
        self.assertEqual(self.record()["left"]["digest"], NEW)
        self.start("two")
        self.bootc(OLD, rollback=NEW)                        # after the restart
        self.run_helper("record")
        result = self.run_helper("rollback")
        self.assertIn("nizho-upgrade: nothing was changed. The version in use is the earlier one, and it already starts by itself.", result.stdout)
        self.assertEqual((result.returncode, self.runs()), (0, ["bootc rollback"]))
        self.assertEqual(self.record()["left"]["digest"], NEW)

    def test_a_look_at_the_newer_version_from_the_start_menu_is_kept_only_by_again(self):
        self.start("one")
        self.bootc(NEW, rollback=OLD, queued=True)           # NEW runs, OLD is the one that starts
        result = self.run_helper("rollback")
        self.assertIn("nothing was changed. The previous version already starts after the next restart.", result.stdout)
        self.assertEqual((self.runs(), self.record()), ([], {}))
        result = self.run_helper("again")
        self.assertIn("the version in use starts from now on", result.stdout)
        self.assertEqual((self.runs(), self.record()), (["bootc rollback"], {}))

    def test_the_hold_notes_the_start_it_was_chosen_in(self):
        # So that Updates says "You chose that here" only until the restart.
        self.start("one")
        self.bootc(NEW, rollback=OLD)
        self.run_helper("rollback")
        self.assertEqual(self.record()["left"]["boot"], "one")

    def test_going_back_never_brings_the_newer_version(self):
        self.start("one")
        self.bootc(OLD, rollback=NEW)                        # no record: read from the days they were built
        result = self.run_helper("rollback")
        self.assertIn("nothing was changed", result.stdout)
        self.assertEqual((self.runs(), self.record()), ([], {}))

    def test_the_hold_is_written_before_the_order_changes_and_taken_back_when_bootc_refuses(self):
        # A power cut between the two must not leave the new order without the hold.
        self.start("one")
        self.bootc(NEW, rollback=OLD)
        self.assertEqual(self.run_helper("rollback").returncode, 0)
        self.assertEqual(json.loads((self.dir / "record-at-rollback.json").read_text())["left"]["digest"], NEW)
        (self.dir / "state/record.json").unlink()
        result = self.run_helper("rollback", FAKE_EXIT="1")
        self.assertEqual(result.returncode, 1)
        self.assertEqual(self.record(), {})
        self.assertNotIn("held back", result.stdout)

    def test_a_hold_whose_change_of_order_never_happened_ends_by_itself(self):
        # The power went between the record and bootc: NEW is still the one that starts, and it runs.
        self.go_back()
        self.start("three")
        self.bootc(NEW, rollback=OLD)
        self.run_helper("record")
        self.assertEqual(self.record(), {})

    def test_a_download_that_ends_while_going_back_does_not_end_the_hold(self):
        """bootc waits for the other download first; that one then notes its own state, from before the change."""
        self.start("one")
        self.bootc(NEW, rollback=OLD)
        (self.dir / "bootc").write_text(BOOTC.replace("exit \"${FAKE_EXIT", f"""if [ "$1" = rollback ]; then
  '{sys.executable}' -I '{SCRIPT}' record
fi
exit \"${{FAKE_EXIT"""))
        self.assertEqual(self.run_helper("rollback").returncode, 0)
        self.assertEqual(self.record().get("left", {}).get("digest"), NEW)

    def test_nothing_is_swapped_while_it_is_not_known_what_is_here(self):
        """`bootc rollback` only swaps, so blindly it would undo a choice made before."""
        for damage in (None, "<html>Sign in to this network</html>"):
            (self.dir / "bootc.json").write_text(damage) if damage else (self.dir / "bootc.json").unlink(missing_ok=True)
            for word in ("rollback", "again"):
                result = self.run_helper(word)
                self.assertEqual(result.returncode, 1, word)
                self.assertIn("Nothing was changed", result.stdout)
        self.assertEqual(self.runs(), [])

    AN_OLDER = "nizho-upgrade: an older version is offered: 44.2. This can happen when an update was taken back."

    def download(self, status, *words):
        """What `bootc upgrade` does to the status, then the helper. `status` is what self.bootc takes."""
        now = (self.dir / "bootc.json").read_text()
        self.bootc(**status)
        (self.dir / "after.json").write_text((self.dir / "bootc.json").read_text())
        (self.dir / "bootc.json").write_text(now)
        (self.dir / "bootc").write_text(BOOTC.replace("exit \"${FAKE_EXIT", """if [ "$1" = upgrade ] && [ "$2" != --check ]; then
  cp "$FAKE_DIR/after.json" "$FAKE_DIR/bootc.json"
fi
exit \"${FAKE_EXIT"""))
        self.log.write_text("")
        return self.run_helper(*(words or ("upgrade", "--quiet")))

    def test_an_update_that_was_taken_back_is_replaced_by_the_older_one_and_then_by_the_next(self):
        """docs/RELEASE-GATE.md: NEW is bad and in use, `latest` is put back to OLD, and later NEWER comes."""
        for here in (None, OLD):                            # OLD is still the previous version here, or not any more
            with self.subTest(here=here):
                self.start("one")
                self.bootc(NEW, rollback=here)
                self.offer(OLD)
                result = self.download({"booted": NEW, "staged": OLD, "rollback": here})
                self.assertEqual((result.returncode, self.runs()), (0, ["bootc upgrade --quiet"]))
                self.assertIn(self.AN_OLDER, result.stdout)                 # the journal of the timer
                self.assertEqual(self.record()["pending"]["digest"], OLD)   # it waits for the restart
                self.assertEqual(self.runs().count("rpm-ostree cleanup --pending"), 0)
                self.start("two")
                self.bootc(OLD, rollback=NEW)
                self.run_helper("record")
                self.run_helper("record-good")
                self.assertEqual(self.record(), {})                         # nothing failed and nothing is held
                self.offer(NEWER)
                result = self.download({"booted": OLD, "staged": NEWER, "rollback": NEW})
                self.assertEqual((result.returncode, self.runs()), (0, ["bootc upgrade --quiet"]))
                self.assertNotIn("older", result.stdout)
                self.start("three")
                self.bootc(NEWER, rollback=OLD)
                self.run_helper("record")
                self.run_helper("record-good")
                self.assertEqual(self.record(), {})

    NOTHING = "layers already present: 65\nNo update available.\n"       # bootc 1.17.6, cli.rs
    CLEANUP = "rpm-ostree cleanup --pending"

    def waits(self, staged=NEW, places=("x:latest", "x:latest"), **status):
        """OLD runs. NEW is bad, was downloaded and waits for the restart. Then something happens to `latest`."""
        self.start("one")
        self.bootc(OLD, staged=staged)
        self.place(places, **status)
        self.run_helper("record")
        self.log.write_text("")

    def place(self, places, staged=(), **status):
        text = json.loads((self.dir / "bootc.json").read_text())
        for slot, place in zip(("booted", "staged"), places):
            if text["status"][slot]:
                text["status"][slot]["image"]["image"] = {"image": place, "transport": "registry"}
        if staged:
            text["status"]["staged"].update(staged)
        text["status"].update(status)
        (self.dir / "bootc.json").write_text(json.dumps(text))

    def cleaning(self):
        """rpm-ostree that really removes the waiting version from what bootc reports."""
        (self.dir / "after.json").write_text(json.dumps({"status": dict(json.loads((self.dir / "bootc.json").read_text())["status"], staged=None)}))
        (self.dir / "rpm-ostree").write_text(RPMOSTREE.replace('[ "$1" != cleanup ]', '[ "$1" = cleanup ] && [ "${FAKE_CLEANUP:-0}" = 0 ] && cp "$FAKE_DIR/after.json" "$FAKE_DIR/bootc.json"\n[ "$1" != cleanup ]'))

    def test_a_waiting_version_is_taken_away_when_latest_is_the_running_one_again(self):
        for words in (("upgrade", "--quiet"), ("upgrade",)):                # the timer and the button
            self.waits()
            self.cleaning()
            got = self.run_helper(*words, FAKE_SAYS=self.NOTHING)
            self.assertEqual((got.returncode, self.runs()), (0, [" ".join(("bootc", *words)), self.CLEANUP]), got.stdout)
            self.assertTrue(got.stdout.startswith(self.NOTHING), "what bootc says is passed on")
            self.assertIn("nizho-upgrade: the version waiting for the restart is not offered any more. It is taken away.", got.stdout)
            self.start("two")
            self.bootc(OLD)
            self.run_helper("record")
            self.assertEqual(self.record(), {}, "it was removed on purpose, so it is not a lost update")

    def test_going_back_right_before_the_taking_away_waits_for_it(self):
        """Confirmed between the look at what waits and the clean-up: the clean-up must not come after the new choice."""
        self.waits()
        self.cleaning()
        (self.dir / "bootc").write_text(BOOTC.replace('  cat "$FAKE_DIR/bootc.json"\n', """  cat "$FAKE_DIR/bootc.json"
  if grep -q '^bootc upgrade' "$FAKE_LOG" && mkdir "$FAKE_DIR/once" 2>/dev/null; then
    "$FAKE_PYTHON" -I "$FAKE_SCRIPT" rollback > /dev/null 2>&1 < /dev/null &
    echo $! > "$FAKE_DIR/going-back"
    for i in 1 2 3 4 5 6 7 8 9 10; do grep -q '^bootc rollback' "$FAKE_LOG" && break; sleep 0.1; done
  fi
"""))
        got = self.run_helper("upgrade", FAKE_SAYS=self.NOTHING, FAKE_PYTHON=sys.executable, FAKE_SCRIPT=str(SCRIPT))
        self.assertEqual(got.returncode, 0, got.stderr)
        pid = int((self.dir / "going-back").read_text())
        end = time.monotonic() + 10
        while time.monotonic() < end and Path(f"/proc/{pid}/cmdline").exists() and Path(f"/proc/{pid}/cmdline").read_bytes():
            time.sleep(0.05)
        self.assertEqual(self.runs(), ["bootc upgrade", self.CLEANUP, "bootc rollback"])
        # Whoever can open the file can keep everyone else waiting.
        self.assertEqual((self.dir / "state" / "lock").stat().st_mode & 0o777, 0o600)

    def test_when_it_cannot_be_taken_away_it_says_that_it_starts(self):
        self.waits()
        self.cleaning()
        got = self.run_helper("upgrade", "--quiet", FAKE_SAYS=self.NOTHING, FAKE_CLEANUP="1")
        self.assertEqual((got.returncode, self.runs()[-1]), (1, self.CLEANUP))
        self.assertIn("nizho-upgrade: it could not be taken away. It starts at the next restart.", got.stdout)
        self.assertEqual(self.record()["pending"]["digest"], NEW)            # and it is watched when it starts

    def test_a_waiting_version_is_replaced_by_the_one_that_is_offered(self):
        """`latest` becomes older than the running one, or newer than the waiting one: bootc puts that in its place."""
        for running, offered, older in ((NEW, OLD, True), (OLD, NEWER, False)):
            with self.subTest(offered=offered):
                self.start("one")
                self.bootc(running, staged=NEWER if older else NEW)
                self.run_helper("record")
                got = self.download({"booted": running, "staged": offered}, "upgrade")
                self.assertEqual((got.returncode, self.runs()), (0, ["bootc upgrade"]))
                self.assertEqual(self.AN_OLDER in got.stdout, older, got.stdout)
                self.assertEqual(self.record()["pending"]["digest"], offered)

    def test_a_waiting_version_is_taken_away_when_latest_goes_back_to_a_held_one(self):
        """OLD runs and NEW is held: left by hand, or it failed its start. NEWER waits, and `latest` becomes NEW again."""
        def waits(why, places=("x:latest", "x:latest")):
            self.start("two")
            self.bootc(OLD, staged=NEWER, rollback=NEW)
            self.place(places)
            (self.dir / "state").mkdir(exist_ok=True)
            pending = {"digest": NEWER, "boot_id": "two", "over": OLD}
            (self.dir / "state/record.json").write_text(json.dumps({why: {"digest": NEW, "version": "44.2"}, "pending": pending}))
            self.offer(NEW)
            self.cleaning()
            self.log.write_text("")
        look = "bootc upgrade --check"
        for why in ("left", "failed"):
            with self.subTest(why):
                waits(why)
                got = self.run_helper("upgrade", "--quiet")
                self.assertEqual((got.returncode, self.runs()), (0, [look, self.CLEANUP]), got.stdout)
                self.assertIn("is not offered any more. It is taken away.", got.stdout)
                self.start("three")
                self.bootc(OLD, rollback=NEW)
                self.run_helper("record")
                self.assertEqual(sorted(self.record()), [why], "still held, and nothing got lost")
                waits(why)
                got = self.run_helper("upgrade", FAKE_CLEANUP="1")
                self.assertEqual(got.returncode, 1)
                self.assertIn("It starts at the next restart.", got.stdout)
                # The registry cannot be read.
                waits(why)
                got = self.run_helper("upgrade", "--quiet", FAKE_EXIT="1")
                self.assertEqual((got.returncode, self.runs()), (1, [look]))
                # It names no digest: what it offers is what was downloaded last, so the waiting one, whatever was seen before.
                waits(why)
                text = json.loads((self.dir / "bootc.json").read_text())
                text["status"]["booted"]["cachedUpdate"] = {"imageDigest": NEW}
                (self.dir / "bootc.json").write_text(json.dumps(text))
                (self.dir / "check.txt").write_text("No changes in: docker://x\n")
                self.assertEqual((self.run_helper("upgrade", "--quiet").returncode, self.runs()), (0, [look]))
                # `bootc switch` by hand.
                waits(why, ("x:latest", "x:candidate"))
                self.assertEqual((self.run_helper("upgrade", "--quiet").returncode, self.runs()), (0, [look]))

    def test_everything_else_that_waits_stays(self):
        for what, case, says in (("the newest version waits", {}, "Staged update present, not changed\n"),
                                 ("nothing waits", {"staged": None}, self.NOTHING),
                                 ("the same image with other settings", {"staged": OLD}, self.NOTHING),
                                 ("`bootc switch` by hand", {"places": ("x:latest", "x:candidate")}, self.NOTHING),
                                 ("`bootc switch` by hand to one version", {"places": ("x:latest", "x@" + NEW)}, self.NOTHING),
                                 ("the person goes back", {"rollbackQueued": True}, self.NOTHING)):
            with self.subTest(what):
                self.waits(**case)
                got = self.run_helper("upgrade", FAKE_SAYS=says)
                self.assertEqual((got.returncode, self.runs()), (0, ["bootc upgrade"]))
        self.waits()
        self.place(("x:latest", "x:latest"), staged={"downloadOnly": True})
        self.run_helper("upgrade", FAKE_SAYS=self.NOTHING)                   # it does not start by itself
        self.waits()
        self.assertEqual(self.run_helper("upgrade", FAKE_SAYS=self.NOTHING, FAKE_EXIT="3").returncode, 3, "bootc failed")
        self.run_helper("check", FAKE_SAYS=self.NOTHING)                     # only looking
        (self.dir / "bootc.json").write_text("not json")
        self.assertEqual(self.run_helper("upgrade", FAKE_SAYS=self.NOTHING).returncode, 0)
        self.assertNotIn(self.CLEANUP, self.runs())

    def test_going_back_by_hand_does_not_block_a_version_that_is_put_back(self):
        """Back from NEWER to NEW by hand. Then `latest` becomes NEW, or OLD, which is older still."""
        def back_by_hand():
            self.start("one")
            self.bootc(NEWER, rollback=NEW)
            self.run_helper("rollback")
            self.start("two")
            self.bootc(NEW, rollback=NEWER)
            self.run_helper("record")
        back_by_hand()
        self.offer(NEW)
        result = self.download({"booted": NEW, "rollback": NEWER})
        self.assertEqual((result.returncode, "older" in result.stdout), (0, False), result.stdout)
        self.assertEqual(self.record()["left"]["digest"], NEWER)            # still not offered again
        back_by_hand()
        self.offer(OLD)
        result = self.download({"booted": NEW, "staged": OLD, "rollback": NEWER})
        self.assertEqual(self.runs(), ["bootc upgrade --check", "bootc upgrade --quiet"])
        self.assertIn(self.AN_OLDER, result.stdout)
        self.assertEqual(self.record()["pending"]["digest"], OLD)

    def test_a_lost_download_comes_again_while_another_version_is_held(self):
        """bootc says "No changes in" for what it downloaded last. That is the lost one here, not the held one."""
        self.go_back()
        self.bootc(OLD, staged=NEWER, rollback=NEW)
        self.run_helper("record")
        self.start("three")
        self.bootc(OLD, rollback=NEW)
        self.run_helper("record")
        self.assertEqual(sorted(self.record()), ["left", "lost"])
        (self.dir / "check.txt").write_text("No changes in: docker://x\n")
        self.assertNotIn("held", self.run_helper("check").stdout)
        self.download({"booted": OLD, "staged": NEWER, "rollback": NEW})
        self.assertEqual(self.runs(), ["bootc upgrade --check", "bootc upgrade --quiet"])
        self.assertEqual(sorted(self.record()), ["left", "pending"])

    def test_check_says_that_the_version_offered_is_older_or_the_one_in_use(self):
        for digest, words in ((OLD, self.AN_OLDER), (NEW, "nizho-upgrade: the version offered is the one in use"), (NEWER, None)):
            self.bootc(NEW)
            status = json.loads((self.dir / "bootc.json").read_text())
            status["status"]["booted"]["cachedUpdate"] = {"imageDigest": digest, "version": "44.2", "timestamp": self.BUILT[digest]}
            (self.dir / "bootc.json").write_text(json.dumps(status))
            self.offer(digest)
            said = self.run_helper("check").stdout
            self.assertEqual("nizho-upgrade:" in said, words is not None, said)
            self.assertIn(words or "", said)

    def test_a_version_from_another_place_was_chosen_by_hand(self):
        self.bootc(NEW, staged=OLD)
        status = json.loads((self.dir / "bootc.json").read_text())
        for slot, place in (("booted", "x"), ("staged", "y")):
            status["status"][slot]["image"]["image"] = {"image": place}
        (self.dir / "bootc.json").write_text(json.dumps(status))
        self.assertNotIn("older", self.run_helper("upgrade", "--quiet").stdout)

    def test_a_look_at_it_from_the_start_menu_does_not_end_the_hold(self):
        self.go_back()
        self.start("three")
        self.bootc(NEW, rollback=OLD, queued=True)
        self.run_helper("record")
        self.run_helper("record-good")
        self.assertEqual(self.record()["left"]["digest"], NEW)

    def test_bringing_it_back_by_hand_ends_the_hold(self):
        self.go_back()
        self.bootc(OLD, staged=NEW)                          # `bootc upgrade` in a terminal
        self.run_helper("record")
        self.assertNotIn("left", self.record())

    def test_without_a_previous_version_nothing_is_held(self):
        self.start("one")
        self.bootc(NEW)
        self.assertEqual(self.run_helper("rollback", FAKE_EXIT="1").returncode, 1)     # bootc: no rollback available
        self.assertEqual(self.record(), {})

    def test_without_internet_nothing_is_downloaded_and_the_reason_is_said(self):
        self.go_back()
        result = self.run_helper("upgrade", "--quiet", FAKE_EXIT="1")
        self.assertEqual(result.returncode, 1)
        self.assertEqual(self.runs(), ["bootc upgrade --check"])
        self.assertIn("Nothing was downloaded, because the version you went back from is held back.", result.stdout)

    def test_an_offer_that_is_on_the_computer_already_is_not_used_while_one_is_held(self):
        self.go_back()
        (self.dir / "check.txt").write_text("No changes in: docker://x\n")
        result = self.run_helper("upgrade", "--quiet")
        self.assertEqual((result.returncode, self.runs()), (0, ["bootc upgrade --check"]))

    def test_going_back_by_itself_uses_the_same_record_and_ends_the_hold(self):
        self.go_back()
        self.bootc(OLD, staged=NEWER, rollback=NEW)
        self.run_helper("record")
        self.start("three")
        self.bootc(NEWER, rollback=OLD)
        self.run_helper("record")
        self.run_helper("record-bad")
        self.start("four")
        self.bootc(OLD, rollback=NEWER)
        self.run_helper("record")
        self.assertEqual(sorted(self.record()), ["failed"])
        self.assertEqual(self.record()["failed"]["digest"], NEWER)
        self.assertEqual(sorted(os.listdir(self.dir / "state")), ["lock", "record.json"])

    def test_a_damaged_hold_never_stops_a_download(self):
        (self.dir / "state").mkdir()
        self.bootc(OLD, rollback=NEW)
        for text in ('{"left": {"version": "1"}}', '{"left": {"digest": null}}', '{"left": "sha256:1"}', '{"left": {"digest": "x"}}'):
            with self.subTest(text=text):
                (self.dir / "state/record.json").write_text(text)
                self.log.write_text("")
                result = self.run_helper("upgrade", "--quiet")
                self.assertEqual((result.returncode, self.runs()), (0, ["bootc upgrade --quiet"]))

    def test_every_place_tells_of_it_in_the_same_words(self):
        read = lambda path: re.sub(r"\\\n\s*", "", (ROOT / path).read_text())     # a Rust string goes on after a backslash
        app, said, recovery = (read(f"nizho-shell/nizho-update/src/{name}.rs") for name in ("status", "operation")), None, read("docs/RECOVERY.md")
        status, operation = app
        helper = SCRIPT.read_text()
        for words in ("until a newer one comes", "you went back from"):
            for name, text in (("status.rs", status), ("operation.rs", operation), ("nizho-upgrade", helper), ("RECOVERY.md", recovery)):
                self.assertIn(words, text, (words, name))
        for button in ('"Keep this version"', '"Use it again"'):
            self.assertIn(button, status)
            self.assertIn(button, recovery)
        # The dashboard and the Updates window take the sentence from the one place.
        for path in ("nizho-shell/nizho-dashboard/src/ui.rs", "nizho-shell/nizho-update/src/main.rs"):
            self.assertIn("nizho_update::status::back_words(", read(path), path)
        self.assertIn("sudo /usr/libexec/nizho-upgrade again", recovery)
        self.assertNotIn("\u2014", status + operation + recovery)

    def test_a_computer_that_cannot_write_the_record_still_goes_back(self):
        # A full disk: going back matters more than the hold, and the helper says what is missing.
        self.start("one")
        self.bootc(NEW, rollback=OLD)
        (self.dir / "state").write_text("")                  # a file where the folder should be
        result = self.run_helper("rollback")
        self.assertEqual((result.returncode, self.runs()), (0, ["bootc rollback"]))
        self.assertIn("could not write the update record", result.stderr)
        self.assertNotIn("held back", result.stdout)


if __name__ == "__main__":
    unittest.main()
