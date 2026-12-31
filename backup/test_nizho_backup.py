import contextlib
import datetime as dt
import importlib.machinery
import importlib.util
import io
import json
import os
import shutil
import signal
import subprocess
import sys
import tempfile
import time
import unittest
from unittest import mock

HERE = os.path.dirname(os.path.abspath(__file__))
loader = importlib.machinery.SourceFileLoader("nizho_backup", os.path.join(HERE, "nizho-backup"))
spec = importlib.util.spec_from_loader("nizho_backup", loader)
nb = importlib.util.module_from_spec(spec)
loader.exec_module(nb)

RESTIC = os.environ.get("NIZHO_RESTIC") or shutil.which("restic")
BOX = ["bwrap", "--unshare-all", "--die-with-parent", "--ro-bind", "/usr", "/usr", "--symlink", "usr/bin", "/bin",
       "--symlink", "usr/lib", "/lib", "--symlink", "usr/lib64", "/lib64", "--proc", "/proc", "--dev", "/dev", "--tmpfs", "/tmp"]
if not shutil.which("bwrap") or subprocess.run(BOX + ["true"], capture_output=True).returncode != 0:
    BOX = None  # not installed, or not allowed here


class Env(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.mkdtemp()
        self.home = os.path.join(self.tmp, "home")
        self.drive = os.path.join(self.tmp, "drive")
        os.makedirs(self.home)
        os.makedirs(self.drive)
        self.old = dict(os.environ)
        os.environ["HOME"] = self.home
        os.environ["XDG_CONFIG_HOME"] = os.path.join(self.home, ".config")

    def tearDown(self):
        os.environ.clear()
        os.environ.update(self.old)
        shutil.rmtree(self.tmp, ignore_errors=True)

    def run_cli(self, *args):
        out, err = io.StringIO(), io.StringIO()
        with contextlib.redirect_stdout(out), contextlib.redirect_stderr(err):
            code = nb.main(list(args))
        return code, out.getvalue(), err.getvalue()


class Rules(Env):
    def test_ago_wording(self):
        now = dt.datetime.now()
        self.assertEqual(nb.ago((now - dt.timedelta(seconds=20)).isoformat()), "just now")
        self.assertEqual(nb.ago((now - dt.timedelta(minutes=30)).isoformat()), "30 minutes ago")
        self.assertEqual(nb.ago((now - dt.timedelta(hours=5)).isoformat()), "5 hours ago")
        self.assertEqual(nb.ago((now - dt.timedelta(days=3)).isoformat()), "3 days ago")
        self.assertEqual(nb.ago("garbage"), "unknown")

    def test_status_before_setup(self):
        code, out, _ = self.run_cli("status")
        self.assertEqual((code, out.strip()), (0, "Backups are not set up."))

    def test_commands_need_setup(self):
        for c in (["now"], ["list"], ["tidy"], ["restore", "a", "--to", self.tmp + "/r"]):
            code, _, err = self.run_cli(*c)
            self.assertEqual(code, 1, c)
            self.assertIn("not set up", err)

    def test_refuses_backup_folder_inside_home(self):
        code, _, err = self.run_cli("setup", "--to", os.path.join(self.home, "backups"))
        self.assertEqual(code, 1)
        self.assertIn("inside your home folder", err)
        self.assertNotIn("--", err, "Settings shows this sentence, and there are no options there")
        self.assertIn("another drive", err)
        self.assertFalse(os.path.exists(nb.key_path()))

    def test_refuses_backup_folder_that_is_a_symlink_into_home(self):
        os.makedirs(os.path.join(self.home, "real"))
        link = os.path.join(self.drive, "link")
        os.symlink(os.path.join(self.home, "real"), link)
        code, _, err = self.run_cli("setup", "--to", os.path.join(link, "repo"))
        self.assertEqual(code, 1)
        self.assertIn("inside your home folder", err)
        self.assertFalse(os.path.exists(nb.key_path()))

    def test_key_removed_when_setup_is_interrupted_or_fails_late(self):
        os.environ["NIZHO_RESTIC"] = os.path.join(self.tmp, "restic")
        with open(os.environ["NIZHO_RESTIC"], "w") as f:
            f.write('#!/bin/sh\ncd "$RESTIC_REPOSITORY"; mkdir -p data/00 index locks snapshots keys; touch keys/k config\n')
        os.chmod(f.name, 0o755)
        for exc in (KeyboardInterrupt(), OSError("disk full")):
            with mock.patch.object(nb, "save_config", side_effect=exc):
                try:
                    self.run_cli("setup", "--to", self.drive)
                except (KeyboardInterrupt, OSError):
                    pass
            self.assertFalse(os.path.exists(nb.key_path()), repr(exc))
            self.assertEqual(os.listdir(self.drive), [], "and no backup that no key opens")
        self.assertEqual(self.run_cli("setup", "--to", self.drive)[0], 0)
        self.assertEqual(sorted(os.listdir(self.drive)), ["config", "data", "index", "keys", "locks", "snapshots"])

    def test_settings_and_key_are_on_the_disk_before_they_count(self):
        """Without it a power cut can leave an empty backup.json or key, and the backup cannot be used any more."""
        seen, sync, replace = [], os.fsync, os.replace
        with mock.patch.object(os, "fsync", lambda fd: (seen.append(("fsync", os.fstat(fd).st_size)), sync(fd))), \
                mock.patch.object(os, "replace", lambda a, b: (seen.append(("replace", os.path.getsize(a))), replace(a, b))):
            nb.save_config({"repo": self.drive, "paths": [self.home]})
            nb.make_key_file("k" * 32)
        size = os.path.getsize(nb.config_path())
        self.assertEqual(seen, [("fsync", size), ("replace", size), ("fsync", 33)])

    def test_existing_key_without_settings_is_kept(self):
        os.makedirs(os.path.dirname(nb.key_path()), exist_ok=True)
        with open(nb.key_path(), "w") as f:
            f.write("precious\n")
        code, _, err = self.run_cli("setup", "--to", self.drive)
        self.assertEqual(code, 1)
        self.assertIn("already exists", err)
        with open(nb.key_path()) as f:
            self.assertEqual(f.read(), "precious\n")

    def test_second_instance_is_refused_while_one_runs(self):
        import fcntl
        nb.save_config({"repo": self.drive, "paths": [self.home]})
        open(os.path.join(self.drive, "config"), "w").close()
        fd = os.open(nb.lock_path(), os.O_WRONLY | os.O_CREAT, 0o600)
        fcntl.flock(fd, fcntl.LOCK_EX)
        try:
            code, _, err = self.run_cli("now")
            self.assertEqual(code, 1)
            self.assertIn("already running", err)
            self.assertEqual(self.run_cli("now", "--quiet"), (0, "", ""))
            self.assertEqual(self.run_cli("status")[0], 0, "status does not need the lock")
        finally:
            os.close(fd)

    def test_ordinary_mistakes_give_plain_errors_not_tracebacks(self):
        nb.save_config({"repo": self.drive, "paths": [self.home]})
        open(os.path.join(self.drive, "config"), "w").close()
        afile = os.path.join(self.tmp, "afile")
        open(afile, "w").close()
        code, _, err = self.run_cli("restore", "a", "--to", afile)
        self.assertEqual(code, 1)
        self.assertNotIn("Traceback", err)
        code, _, err = self.run_cli("restore", "a", "--to", os.path.join(self.tmp, "r"), "--snapshot=--password-file=x")
        self.assertEqual(code, 1)
        self.assertIn("snapshot", err)
        os.makedirs(os.path.join(self.tmp, "ro"), mode=0o500)
        if os.geteuid() != 0:
            code, _, err = self.run_cli("restore", "a", "--to", os.path.join(self.tmp, "ro", "x"))
            self.assertEqual(code, 1)
            self.assertNotIn("Traceback", err)
        with open(nb.config_path(), "w") as f:
            f.write("[1, 2]")
        for c in (["status"], ["now"], ["list"]):
            code, _, err = self.run_cli(*c)
            self.assertEqual(code, 1, c)
            self.assertIn("damaged", err)

    def test_a_backup_dated_in_the_future_is_not_called_recent(self):
        future = (dt.datetime.now() + dt.timedelta(days=30)).isoformat()
        self.assertEqual(nb.ago(future), "unknown")

    def test_missing_restic_is_said_plainly(self):
        os.environ["NIZHO_RESTIC"] = ""
        os.environ["PATH"] = "/nonexistent"
        code, _, err = self.run_cli("setup", "--to", self.drive)
        self.assertEqual(code, 1)
        self.assertIn("restic is not installed", err)
        self.assertFalse(os.path.exists(nb.key_path()), "no key file is left behind after a failed setup")

    def test_quiet_run_with_drive_missing_is_silent(self):
        nb.save_config({"repo": os.path.join(self.tmp, "gone"), "paths": [self.home]})
        code, out, err = self.run_cli("now", "--quiet")
        self.assertEqual((code, out, err), (0, "", ""))

    def test_status_when_drive_missing(self):
        nb.save_config({"repo": os.path.join(self.tmp, "gone"), "paths": [self.home],
                        "last_ok": (dt.datetime.now() - dt.timedelta(days=2)).isoformat()})
        _, out, _ = self.run_cli("status")
        self.assertIn("2 days ago", out)
        self.assertIn("not connected", out)

    def test_damage_is_told_when_the_same_file_has_a_second_error(self):
        # restic 0.16.4 word for word: the file is damaged, and then the time of the file that is not there cannot be set.
        name, damage, full = "/t/Work/film: one.bin", "ciphertext verification failed", "write /t/x: no space left on device"
        for errors in ((damage, "UtimesNano: no such file or directory"), (damage, full), (full, damage)):
            said = "".join(f"ignoring error for {name}: {e}\n" for e in errors) + "Fatal: There were 2 errors\n"
            lost = nb.not_restored(said, self.tmp, lambda paths: {name})
            self.assertEqual(list(lost), [name])
            text = str(nb.incomplete(["Work/film: one.bin"], lost[name], self.tmp, True, self.tmp))
            self.assertIn("Part of the backup could not be read.", text)
            self.assertEqual("That disk is full." in text, full in errors)

    def test_a_whole_file_whose_time_could_not_be_set_is_not_missing(self):
        said = "ignoring error for /t/Work/a.txt: UtimesNano: operation not permitted\nFatal: There were 1 errors\n"
        self.assertEqual(list(nb.not_restored(said, self.tmp)), ["/t/Work/a.txt"])   # it is not there
        os.makedirs(os.path.join(self.tmp, "t/Work"))
        open(os.path.join(self.tmp, "t/Work/a.txt"), "w").close()
        self.assertEqual(nb.not_restored(said, self.tmp), {})

    def test_the_last_line_of_restic_cannot_steer_the_terminal(self):
        self.assertNotIn("\x1b", str(nb.ResticFail(1, "Fatal: /t/\x1b[2Jname")))

    def test_restore_rejects_paths_outside_home(self):
        nb.save_config({"repo": self.drive, "paths": [self.home]})
        open(os.path.join(self.drive, "config"), "w").close()
        for bad in ("/etc/passwd", "../outside"):
            code, _, err = self.run_cli("restore", bad, "--to", os.path.join(self.tmp, "r"))
            self.assertEqual(code, 1, bad)


class StandIn(Env):
    """restic is a stand-in here; gdbus only writes its arguments down."""

    def setUp(self):
        super().setUp()
        self.log = os.path.join(self.tmp, "notified")
        self.restic = self.script("restic", "exit 1")
        os.environ["NIZHO_RESTIC"] = self.restic
        os.environ["NIZHO_GDBUS"] = self.script("gdbus", f'echo "$@" >> "{self.log}"')
        open(os.path.join(self.drive, "config"), "w").close()
        nb.save_config({"repo": self.drive, "paths": [self.home]})

    def script(self, name, body):
        path = os.path.join(self.tmp, name)
        with open(path, "w") as f:
            f.write("#!/bin/sh\n" + body + "\n")
        os.chmod(path, 0o755)
        return path

    def told(self):
        try:
            with open(self.log) as f:
                return len(f.read().splitlines())
        except FileNotFoundError:
            return 0


class ScheduledFailure(StandIn):
    """A failed timer run is said once."""

    def test_it_is_said_once_until_a_backup_works_again(self):
        for _ in range(3):
            self.assertEqual(self.run_cli("now", "--quiet")[0], 1)
        self.assertEqual(self.told(), 1)
        self.assertIn("The latest scheduled backup failed.", self.run_cli("status")[1])
        self.script("restic", "exit 0")
        self.assertEqual(self.run_cli("now", "--quiet")[0], 0)
        self.assertNotIn("failed", self.run_cli("status")[1])
        self.script("restic", "exit 1")
        self.run_cli("now", "--quiet")
        self.assertEqual(self.told(), 2)

    def test_a_run_by_hand_says_it_on_the_screen_only(self):
        code, _, err = self.run_cli("now")
        self.assertEqual(code, 1)
        self.assertIn("restic stopped with an error", err)
        self.assertEqual(self.told(), 0)

    def test_a_missing_drive_is_not_a_failure(self):
        os.remove(os.path.join(self.drive, "config"))
        self.assertEqual(self.run_cli("now", "--quiet")[0], 0)
        self.assertEqual(self.told(), 0)

    def test_a_notification_that_did_not_arrive_is_tried_again(self):
        self.script("gdbus", "exit 1")
        self.run_cli("now", "--quiet")
        self.script("gdbus", f'echo "$@" >> "{self.log}"')
        self.run_cli("now", "--quiet")
        self.assertEqual(self.told(), 1)


class Reason(StandIn):
    """Why a backup failed stays readable until one works. The words are those of the real restic 0.19.1 and 0.16.4."""

    def fails_with(self, words, code=1):
        with open(os.path.join(self.tmp, "words"), "w") as f:
            f.write(words.replace("REPO", self.drive))
        self.script("restic", f'[ "$1" = backup ] || exit 0; cat "{self.tmp}/words" >&2; exit {code}')

    def problem(self):
        return json.loads(self.run_cli("status", "--json")[1]).get("problem")

    def test_each_reason_is_told_apart(self):
        lock = "unable to create lock in backend: "
        for want, code, words in (
                ("full", 1, "Fatal: unable to save snapshot: write REPO/data/ab/abcd-tmp-1: no space left on device"),
                ("full", 1, '{"message_type":"exit_error","code":1,"message":"' + lock + 'write REPO/locks/ab: no space left on device"}'),
                ("full_tmp", 1, f"Fatal: unable to save snapshot: Write: write {tempfile.gettempdir()}/restic-temp-pack-1: no space left on device"),
                ("full_any", 1, "Fatal: no space left on device"),
                ("readonly", 1, lock + "open REPO/locks/ab-tmp-1: read-only file system"),
                ("denied", 1, lock + "open REPO/locks/ab-tmp-1: permission denied"),
                ("key", 12, '{"message_type":"exit_error","code":12,"message":"Fatal: wrong password or no key found"}'),
                ("key", 1, "Fatal: wrong password or no key found"),
                ("nokey", 1, "Resolving password failed: Fatal: /home/u/.config/nizho/backup.key does not exist"),
                ("nokey", 1, "Fatal: an empty password is not allowed by default."),
                ("damaged", 1, "Error loading snapshot 66f9: LoadRaw(<snapshot/66f9>): invalid data returned"),
                ("damaged", 3, "tree bc59 could not be loaded; the repository could be damaged: ReadFull"),
                ("locked", 11, "unable to create lock in backend: repository is already locked by PID 5"),
                ("unknown", 1, "Fatal: something new"),
                ("unknown", 1, "error: open /home/u/file: permission denied"),
                ("unknown", 2, "panic: runtime error: slice bounds out of range [16:8]"),
                ("unknown", 1, "")):
            with self.subTest(words=words):
                self.fails_with(words, code)
                self.assertEqual(self.run_cli("now")[0], 1)
                self.assertEqual(self.problem()["kind"], want)

    def test_an_unknown_reason_says_so_and_keeps_the_exact_words(self):
        self.fails_with("Fatal: something new")
        code, _, err = self.run_cli("now")
        self.assertIn("Fatal: something new", err)
        self.assertEqual(err.strip().splitlines()[-1], "nizho-backup: The reason is not known to Nizho.")
        self.assertIn("The reason is not known to Nizho.", self.problem()["text"])
        self.assertIn("Fatal: something new", self.problem()["detail"])
        self.assertNotIn("something new", self.run_cli("status")[1])
        self.assertIn("something new", self.run_cli("status", "--detail")[1])

    def test_it_stays_until_a_backup_works(self):
        self.fails_with("write REPO/data/ab: no space left on device")
        for how in (["now"], ["now", "--quiet"]):
            self.run_cli(*how)
            for _ in range(2):
                text = self.run_cli("status")[1]
                self.assertIn("The backup drive is full. Delete other files from it, but keep the folder drive.", text)
        self.assertIn("The latest scheduled backup failed.", text)
        self.script("restic", "exit 0")
        self.assertEqual(self.run_cli("now")[0], 0)
        self.assertIsNone(self.problem())
        self.assertEqual(self.run_cli("status")[1].strip(), "Last backup: just now.")
        self.assertEqual(list(nb.read_record()), ["half"], "only that the failed one left something on the drive")
        self.assertEqual(self.run_cli("tidy")[0], 0)
        self.assertFalse(os.path.exists(nb.record_path()))

    def test_a_backup_started_by_hand_is_not_called_a_scheduled_one(self):
        self.run_cli("now")
        self.assertIn("The latest backup failed.", self.run_cli("status")[1])

    def test_a_failure_noted_by_an_older_version_says_that_the_reason_was_not_saved(self):
        nb.save_config({"repo": self.drive, "paths": [self.home], "last_failed": "2026-12-20T10:00:00"})
        self.assertIn("The reason was not saved.", self.run_cli("status")[1])

    def test_a_step_that_is_not_possible_now_is_not_offered(self):
        self.run_cli("now")
        os.remove(os.path.join(self.drive, "config"))
        text = self.problem()["text"]
        self.assertIn("Connect the backup drive to try again.", text)
        self.assertNotIn("Press Back up now", text)

    def test_a_missing_drive_is_told_and_not_called_missing_when_it_is_back(self):
        os.remove(os.path.join(self.drive, "config"))
        self.assertEqual(self.run_cli("now")[0], 1)
        self.assertIn("may not be connected", self.problem()["text"])
        open(os.path.join(self.drive, "config"), "w").close()
        self.assertIn("It is there now.", self.problem()["text"])

    def test_the_record_is_readable_by_its_owner_only(self):
        os.umask(0o022)
        self.fails_with("write REPO/data/ab: no space left on device")
        self.run_cli("now")
        for path in (nb.record_path(), nb.config_path()):
            self.assertEqual(oct(os.stat(path).st_mode & 0o777), "0o600", path)
        self.assertEqual([n for n in os.listdir(nb.config_dir()) if n.startswith(".backup-")], [])

    def test_the_timers_run_writes_no_names_into_the_system_log(self):
        self.fails_with("Fatal: open REPO/Documents/letter.odt: permission denied")
        code, out, err = self.run_cli("now", "--quiet", "--scheduled")
        self.assertEqual((code, out, err), (1, "", 'nizho-backup: the daily run of "now" failed (denied).\n'))
        self.script("restic", f'cat "{self.tmp}/words" >&2; exit 1')
        code, out, err = self.run_cli("tidy", "--scheduled")
        self.assertEqual((code, out, err), (1, "", 'nizho-backup: the daily run of "tidy" failed.\n'))
        with open(nb.config_path(), "w") as f:
            f.write("[]")
        self.assertNotIn(self.home, self.run_cli("now", "--quiet", "--scheduled")[2])

    def test_a_drive_that_is_away_is_no_error_for_the_timers_tidying(self):
        os.remove(os.path.join(self.drive, "config"))
        self.assertEqual(self.run_cli("tidy", "--scheduled"), (0, "", ""))

    def test_a_damaged_record_is_not_a_crash(self):
        for text in ("", "[]", '{"failed": 3}', '{"failed": {}}', '{"running": {"pid": "x"}}', '{"failed": {"kind": ["a"]}}',
                     '{"unsaved": {}}', '{"unsaved": {"count": "x", "items": 3}}',
                     '{"unsaved": {"items": [3, ["a"]]}}'):
            with open(nb.record_path(), "w") as f:
                f.write(text)
            code, out, err = self.run_cli("status")
            self.assertEqual((code, err), (0, ""), text)

    def test_files_that_were_not_saved_are_counted_only_when_each_is_named(self):
        def error(item, during="archival"):
            return json.dumps({"message_type": "error", "error": {"message": "open x: permission denied"}, "during": during, "item": item})
        for lines, count, text in (([error(self.home + "/a"), error(self.home + "/a"), error("/b"), error(self.home + "/c", "scan")], 2, "2 files or folders"),
                                   ([error(self.home + "/a"), error("")], None, "Some files or folders"),
                                   ([], None, "Some files or folders")):
            self.fails_with("\n".join(lines) + "\nWarning: at least one source file could not be read", 3)
            self.assertEqual(self.run_cli("now")[0], 0)
            unsaved = json.loads(self.run_cli("status", "--json")[1])["unsaved"]
            self.assertEqual(unsaved["count"], count)
            self.assertTrue(unsaved["text"].startswith(text))
        out, err = self.run_cli("now", "--quiet", "--scheduled")[1:]
        self.assertNotIn(self.home, out + err)

    def test_a_backup_that_is_cut_off_is_told_as_one(self):
        self.script("restic", f'touch "{self.tmp}/began"; exec sleep 30')
        tool = subprocess.Popen([os.path.join(HERE, "nizho-backup"), "now"], start_new_session=True,
                                stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
        while not os.path.exists(os.path.join(self.tmp, "began")):
            time.sleep(0.02)
        self.assertIsNone(self.problem(), "still running")
        os.killpg(tool.pid, signal.SIGKILL)
        tool.wait()
        self.assertIn("The backup was stopped before it finished.", self.run_cli("status")[1])


class Open(StandIn):
    def test_a_folder_without_a_backup_and_one_with_only_a_part(self):
        os.unlink(nb.config_path())
        for part, sentence in ((None, "does not hold a backup"), ("config", "does not hold a backup")):
            if part:
                open(os.path.join(self.drive, part), "w").close()
            self.assertIn(sentence, self.run_cli("open", "--from", self.drive)[2])
        self.assertIn("holds part of a backup", self.run_cli("setup", "--to", self.drive)[2])


class Drive(StandIn):
    """What "status" says about the backup drive: its name and free space, also while it is away."""

    def setUp(self):
        super().setUp()
        self.mount = os.path.join(self.tmp, "T7")
        self.drive = os.path.join(self.mount, "nizho-backup")
        self.plug()
        self.disk = {"vendor": "Samsung ", "model": "PSSD T7", "tran": "usb", "label": None}
        self.source, self.fstype = "/dev/sdz1", "exfat"
        os.environ["PATH"] = self.tmp + os.pathsep + os.environ["PATH"]
        self.script("findmnt", f'cat "{self.tmp}/fs.json"')
        self.script("lsblk", f'cat "{self.tmp}/lsblk.json"')
        ismount = os.path.ismount
        self.free = 412_700_000_000
        self.patches = [mock.patch.object(nb.os.path, "ismount", lambda p: os.path.isdir(p) if p == self.mount else ismount(p)),
                        mock.patch.object(nb, "free_bytes", lambda folder: self.free)]
        for p in self.patches:
            p.start()
            self.addCleanup(p.stop)
        nb.save_config({"repo": self.drive, "paths": [self.home]})

    def plug(self):
        os.makedirs(self.drive, exist_ok=True)
        open(os.path.join(self.drive, "config"), "w").close()

    def seen(self, **disk):
        self.disk.update(disk)
        with open(os.path.join(self.tmp, "fs.json"), "w") as f:
            json.dump({"filesystems": [{"source": self.source, "target": self.mount, "fstype": self.fstype, "uuid": "AB12"}]}, f)
        with open(os.path.join(self.tmp, "lsblk.json"), "w") as f:
            json.dump({"blockdevices": [{"name": "sdz1", "type": "part", "label": self.disk["label"], "vendor": None, "model": None,
                                         "children": [{**self.disk, "label": None, "name": "sdz", "type": "disk"}]}]}, f)
        code, out, err = self.run_cli("status", "--json")
        self.assertEqual((code, err), (0, ""))
        return json.loads(out)["drive"]

    def test_name_and_free_space(self):
        self.assertEqual(self.seen(), {"name": "Samsung PSSD T7", "folder": "nizho-backup", "free_gb": 412, "nearly_full": False})

    def test_a_name_that_says_nothing_gives_way_to_the_label_and_then_to_the_kind(self):
        for disk, name in ((dict(vendor="Samsung", model="Samsung T5"), "Samsung T5"),
                           (dict(vendor="ATA", model="CT500MX500SSD1", label="Backups"), "Backups"),
                           (dict(vendor="ATA", model="CT500MX500SSD1", label=None), "CT500MX500SSD1"),
                           (dict(vendor="Generic", model="USB Storage", label="Holiday"), "Holiday"),
                           (dict(vendor="VendorCo", model="Mass Storage Device", label=None), "USB drive"),
                           (dict(vendor=None, model="USB DISK 3.0"), "USB drive"),
                           (dict(vendor=None, model=None, tran="sata"), "Unnamed drive"),
                           (dict(label="\u0b95\u0bbe\u0baa\u0bcd\u0baa\u0bc1"), "\u0b95\u0bbe\u0baa\u0bcd\u0baa\u0bc1"),
                           (dict(label="a\nb\u202ec"), "a b c"),
                           (dict(label="x" * 300), "x" * 59 + "\u2026")):
            self.assertEqual(self.seen(**disk)["name"], name, disk)
        self.fstype, self.source = "nfs4", "nas:/copies"
        self.assertEqual(self.seen()["name"], "Network folder")

    def test_an_encrypted_drive_is_named_by_the_disk_under_it_and_a_join_of_two_by_its_label(self):
        self.seen()
        disk = {"name": "sdz", "type": "disk", "vendor": "WD", "model": "Elements 25A3", "tran": "usb", "label": None}
        chain = {"name": "luks-1", "type": "crypt", "label": "Copies", "children": [{"name": "sdz1", "type": "part", "label": None, "children": [disk]}]}
        fs = {"source": "/dev/mapper/luks-1", "fstype": "ext4"}
        with mock.patch.object(nb, "asked", lambda command: {"blockdevices": [chain]}):
            self.assertEqual(nb.drive_name(fs), "WD Elements 25A3")
        chain["children"].append({"name": "sdy", "type": "disk", "vendor": "WD", "model": "Other", "tran": "usb"})
        with mock.patch.object(nb, "asked", lambda command: {"blockdevices": [chain]}):
            self.assertEqual(nb.drive_name(fs), "Copies")

    def test_away_it_keeps_the_name_and_the_last_number_with_its_day(self):
        self.seen()
        shutil.rmtree(self.mount)
        away = self.seen()
        self.assertEqual(away, {"name": "Samsung PSSD T7", "free_gb": 412, "seen": dt.date.today().isoformat()})
        self.assertIn("The backup drive is not connected.", self.run_cli("status")[1])
        # Of another backup nothing is said.
        nb.save_config({"repo": "/elsewhere/nizho-backup", "paths": [self.home]})
        self.assertEqual(self.seen(), {})

    def test_a_drive_that_is_there_without_the_folder_is_not_called_away(self):
        self.seen()
        shutil.rmtree(self.drive)
        self.assertEqual(self.seen(), {"name": "Samsung PSSD T7", "folder_gone": True})
        self.assertIn("The backup folder was not found.", self.run_cli("status")[1])
        # Another drive in its place is not this one.
        with open(os.path.join(self.tmp, "fs.json"), "w") as f:
            json.dump({"filesystems": [{"source": "/dev/sdy1", "target": self.mount, "fstype": "exfat", "uuid": "CD34"}]}, f)
        self.assertNotIn("folder_gone", json.loads(self.run_cli("status", "--json")[1])["drive"])

    def test_nearly_full_is_said_under_5_gb_and_not_beside_full(self):
        for free, nearly in ((5 * 10**9, False), (5 * 10**9 - 1, True), (0, True)):
            self.free = free
            self.assertEqual(self.seen()["nearly_full"], nearly, free)
        nb.write_record({"failed": {"kind": "full", "when": "2026-12-02T10:00:00"}})
        self.assertNotIn("nearly_full", self.seen())

    def test_a_number_that_cannot_be_read_is_left_out_and_never_0(self):
        self.free = None
        self.assertEqual(self.seen(), {"name": "Samsung PSSD T7", "folder": "nizho-backup"})
        shutil.rmtree(self.mount)
        self.assertEqual(self.seen(), {"name": "Samsung PSSD T7"})
        self.patches[1].stop()
        self.assertIsNone(nb.free_bytes("/nowhere/at/all"))
        with mock.patch.object(nb.os, "statvfs", lambda folder: mock.Mock(f_blocks=0, f_bavail=0, f_frsize=4096)):
            self.assertIsNone(nb.free_bytes(self.home), "some network folders count nothing")
        self.patches[1].start()

    def test_the_folder_is_told_from_the_top_of_the_drive(self):
        for inside, folder in (("old/laptop/nizho-backup", "old/laptop/nizho-backup"), ("", "")):
            self.drive = os.path.join(self.mount, inside).rstrip("/")
            self.plug()
            nb.save_config({"repo": self.drive, "paths": [self.home]})
            self.assertEqual(self.seen()["folder"], folder)

    def test_without_the_system_programs_the_status_still_works(self):
        self.seen()
        self.script("findmnt", "exit 1")
        self.script("lsblk", "echo not json")
        self.assertEqual(self.seen()["name"], "Samsung PSSD T7", "what was known stays")
        os.unlink(nb.drive_path())
        self.assertEqual(self.seen(), {"name": "Unnamed drive", "folder": "nizho-backup", "free_gb": 412, "nearly_full": False})
        for broken in ("[]", "{", '{"repo": 3}'):
            with open(nb.drive_path(), "w") as f:
                f.write(broken)
            self.seen()

    def test_the_drive_unplugged_in_the_middle_leaves_what_was_kept(self):
        self.seen()
        def unplugged(folder):
            shutil.rmtree(self.mount)
            return 7
        self.patches[1].stop()
        with mock.patch.object(nb, "free_bytes", unplugged):
            self.assertEqual(self.seen()["free_gb"], 412)
        self.patches[1].start()

    def test_the_kept_file_is_yours_only_and_is_written_only_when_something_changed(self):
        self.seen()
        first = os.stat(nb.drive_path())
        self.assertEqual(first.st_mode & 0o777, 0o600)
        self.free += 10**6
        self.seen()
        self.assertEqual(os.stat(nb.drive_path()).st_ino, first.st_ino)

    def test_a_backup_keeps_it_too(self):
        self.seen()
        os.unlink(nb.drive_path())
        self.script("restic", "exit 0")
        self.assertEqual(self.run_cli("now", "--quiet")[0], 0)
        self.assertEqual(nb.seen_drive(nb.need_config())["name"], "Samsung PSSD T7")


class Series(StandIn):
    def test_tidying_names_one_series_and_never_all(self):
        log = os.path.join(self.tmp, "args")
        self.script("restic", f"""echo "$@" >> "{log}"; echo '[]'""")
        for bad in (None, "", 5, "nizho-", "laptop"):
            nb.save_config({"repo": self.drive, "paths": [self.home], "id": bad, "machine": getattr(nb, "machine", str)()})
            open(log, "w").close()
            self.assertEqual(self.run_cli("tidy")[0], 0)
            with open(log) as f:
                self.assertRegex(f.readline(), r"^forget --host nizho-[0-9a-f]{16} --tag nizho --prune ")

    def test_a_full_drive_with_copies_that_are_not_tidied_says_so(self):
        self.script("restic", f'echo "write {self.drive}/data/x: no space left on device" >&2; exit 1')
        words = "The drive also holds copies that Nizho does not remove"
        for others, said in ((0, False), (3, True)):
            nb.save_config(dict(nb.load_config(), others=others))
            self.run_cli("now")
            self.assertEqual(words in self.run_cli("status")[1], said)

    def test_status_says_whether_the_drive_holds_something_to_get_back(self):
        for change, holds in (({}, False), ({"others": 3}, True), ({"last_ok": "2026-12-26T09:00:00"}, True)):
            cfg = {k: v for k, v in nb.load_config().items() if k not in ("others", "last_ok")}
            nb.save_config(dict(cfg, **change))
            self.assertEqual(json.loads(self.run_cli("status", "--json")[1])["has_copies"], holds)


class Room(StandIn):
    def ran(self, second, free):
        """Which restic commands run when the first try finds the drive full and the next one ends with SECOND."""
        log = os.path.join(self.tmp, "ran")
        first, then = "write DRIVE/data/x: no space left on device", second
        self.script("restic", f"""echo "$1" >> "{log}"; case "$1" in backup) if [ -e "{self.tmp}/tried" ]; then echo "{then}" >&2
                else touch "{self.tmp}/tried"; echo "{first}" >&2; fi; exit 1;; snapshots) echo '[]';; esac""".replace("DRIVE", self.drive))
        for old in (log, os.path.join(self.tmp, "tried")):
            with contextlib.suppress(FileNotFoundError):
                os.unlink(old)
        sizes = iter(free)
        with mock.patch.object(nb, "free_space", lambda folder: next(sizes)):
            self.assertEqual(self.run_cli("now")[0], 1)
        with open(log) as f:
            return [x for x in f.read().split() if x != "snapshots"]

    def test_only_a_full_drive_is_cleaned_and_not_a_damaged_one(self):
        big, small = nb.LITTLE * 2, nb.LITTLE // 2
        full, damaged = "write DRIVE/data/x: no space left on device", "ciphertext verification failed"
        self.assertEqual(self.ran(full, (big, big, big + 1)), ["backup", "forget", "prune", "backup", "prune"])
        self.assertEqual(self.ran(damaged, (big, big, big + 1)), ["backup", "forget", "prune", "backup"])
        self.assertIn("Do not delete anything on the drive.", self.run_cli("status")[1])
        # The next day there is little room. A drive that was found damaged is left as it is.
        self.script("restic", f'echo "$1" >> "{self.tmp}/ran2"; echo "{damaged}" >&2; exit 1')
        with mock.patch.object(nb, "free_space", lambda folder: small):
            self.run_cli("now")
        with open(os.path.join(self.tmp, "ran2")) as f:
            self.assertEqual(f.read().split(), ["backup"])


class WithoutLock(StandIn):
    def asked(self, words, *args):
        """How restic was started, when its lock fails with WORDS."""
        log = os.path.join(self.tmp, "args")
        self.script("restic", f"""echo "$@" >> "{log}"; case "$*" in *--no-lock*) echo '[]';; *)
            echo "unable to create lock in backend: {words.replace('REPO', self.drive)}" >&2; exit 1;; esac""")
        self.run_cli(*args)
        with open(log) as f:
            asked = f.read().splitlines()
        os.unlink(log)
        return ["--no-lock" in line.split() for line in asked]

    def test_reading_goes_on_without_a_lock_only_when_the_lock_could_not_be_written(self):
        full, read_only = "write REPO/locks/ab-tmp-1: no space left on device", "open REPO/locks/ab-tmp-1: read-only file system"
        for words in (full, read_only):
            for args in (["list"], ["snapshots", "--json"], ["ls"], ["restore", "a", "--to", os.path.join(self.tmp, "r")]):
                self.assertEqual(self.asked(words, *args), [False, True], (words, args))
        for words in ("open REPO/locks/ab-tmp-1: permission denied", "something new"):
            self.assertEqual(self.asked(words, "list"), [False], words)
        self.assertNotIn(True, self.asked("repository is already locked by PID 5", "list"))

    def test_nothing_is_ever_written_without_a_lock(self):
        for words in ("write REPO/locks/ab-tmp-1: no space left on device", "open REPO/locks/ab-tmp-1: read-only file system"):
            for args in (["now"], ["now", "--quiet"], ["tidy"], ["tidy", "--scheduled"]):
                self.assertEqual(set(self.asked(words, *args)), {False}, (words, args))


class LeftOut(StandIn):
    def run_with(self, *names, how=("now", "--quiet")):
        lines = "".join(f"""echo '{{"message_type":"error","item":"{self.home}/{n}","error":{{"message":"open x: permission denied"}}}}' >&2\n""" for n in names)
        self.script("restic", lines + ("exit 3" if names else "exit 0"))
        self.assertEqual(self.run_cli(*how)[0], 0)
        return self.told()

    def test_a_daily_run_says_it_once_and_again_only_for_others(self):
        self.assertEqual(self.run_with("a"), 1)
        with open(self.log) as f:
            self.assertIn("Some files were not saved", f.read())
        self.assertEqual(self.run_with("a"), 1, "not every day")
        self.assertEqual(self.run_with("a", "b"), 2)
        self.assertEqual(self.run_with("b"), 2, "fewer is no news")
        self.assertEqual(self.run_with(), 2)
        self.assertEqual(self.run_with("a"), 2, "a file that comes and goes is not told each time")
        self.assertNotIn("not saved", (self.run_with(), self.run_cli("status")[1])[1])

    def test_a_run_by_hand_shows_it_on_the_page_only(self):
        self.assertEqual(self.run_with("a", how=("now",)), 0)
        self.assertEqual(self.run_with("a"), 0, "the page said so already")

    def test_one_that_did_not_arrive_is_tried_again(self):
        os.environ["NIZHO_GDBUS"] = "/bin/false"
        self.run_with("a")
        os.environ["NIZHO_GDBUS"] = os.path.join(self.tmp, "gdbus")
        self.assertEqual(self.run_with("a"), 1)


class Words(StandIn):
    def test_words_that_are_not_utf_8_are_no_crash(self):
        self.script("restic", "printf 'open /x/caf\\351: something new\\n' >&2; exit 1")
        self.assertEqual(self.run_cli("now")[0], 1)
        problem = json.loads(self.run_cli("status", "--json")[1])["problem"]
        self.assertEqual(problem["kind"], "unknown", "it was not stopped, it failed")
        self.assertIn("something new", problem["detail"])

    def test_a_file_name_cannot_steer_the_terminal(self):
        path = self.home + "/a\x1b[2Jb\nc"
        # What the real restic 0.19.1 (Fedora 44) and 0.16.4 (Ubuntu 24.04, no reason) write for this file.
        for error, reason in (({"message": f"{path}: open {path}: permission denied"}, ": permission denied"), ({}, "")):
            line = json.dumps({"message_type": "error", "error": error, "during": "archival", "item": path})
            # Not echo: in some shells (dash, Ubuntu's sh) it turns the \n of the JSON into a line break.
            self.script("restic", f"printf '%s\\n' '{line}' >&2; exit 3")
            self.run_cli("now")
            out = self.run_cli("status", "--detail")[1]
            self.assertNotIn("\x1b", out)
            self.assertIn("  a\ufffd[2Jb\ufffdc" + reason, out.splitlines())


class KeyFile(StandIn):
    """Someone saves their own key file while the program runs. It is never removed."""

    def setUp(self):
        super().setUp()
        os.unlink(nb.config_path())
        self.save = f'echo precious > "{nb.key_path()}.new"; mv "{nb.key_path()}.new" "{nb.key_path()}"\n'

    def kept(self):
        with open(nb.key_path()) as f:
            self.assertEqual(f.read(), "precious\n")
        self.assertIsNone(nb.load_config())

    def test_while_a_backup_is_opened(self):
        os.makedirs(os.path.join(self.drive, "keys", "k"))
        self.script("restic", self.save + 'echo "[]"')
        with mock.patch("sys.stdin", io.StringIO("mine\n")):
            code, _, err = self.run_cli("open", "--from", self.drive)
        self.kept()
        self.assertEqual((code, "Another recovery key is already on this computer." in err), (1, True), err)

    def test_while_a_set_up_fails(self):
        os.unlink(os.path.join(self.drive, "config"))
        self.script("restic", self.save + "exit 1")
        self.assertEqual(self.run_cli("setup", "--to", self.drive)[0], 1)
        self.kept()


class SetupRefused(StandIn):
    def setUp(self):
        super().setUp()
        os.unlink(nb.config_path())
        os.unlink(os.path.join(self.drive, "config"))
        self.repo = os.path.join(self.drive, "b")

    def refused(self, words, sentence):
        code, _, err = self.run_cli("setup", "--to", self.repo)
        self.assertEqual(code, 1)
        self.assertIn(words, err)
        self.assertTrue(err.strip().splitlines()[-1].startswith("nizho-backup: " + sentence), err)
        self.assertFalse(os.path.exists(nb.key_path()))
        self.assertIsNone(nb.load_config())

    def test_the_reason_and_the_exact_words(self):
        for words, sentence in (("write REPO/keys/ab-tmp-1: no space left on device", "That drive is full."),
                                ("open REPO/keys/ab-tmp-1: read-only file system", "That drive is read-only"),
                                ("Fatal: something new", "Backups could not be set up. The reason is not known to Nizho.")):
            words = words.replace("REPO", self.repo)
            self.script("restic", f'echo "{words}" >&2; exit 1')
            self.refused(words, sentence)

    def test_a_folder_you_may_not_write_to(self):
        if os.geteuid() == 0:
            self.skipTest("root may write everywhere")
        os.chmod(self.drive, 0o500)
        self.refused("Permission denied", "You do not have permission to write to that folder.")
        os.chmod(self.drive, 0o700)

    def test_what_a_failed_setup_wrote_is_taken_back_but_nothing_else(self):
        self.script("restic", 'mkdir -p "$RESTIC_REPOSITORY/keys" "$RESTIC_REPOSITORY/data/00" "$RESTIC_REPOSITORY/snapshots"\n'
                              'touch "$RESTIC_REPOSITORY/keys/k"; exit 1')
        self.refused("", "Backups could not be set up.")
        self.assertEqual(os.listdir(self.repo), [])
        # What stood in the folder before is left as it is, and nothing is added to it.
        with open(os.path.join(self.repo, "letter.txt"), "w") as f:
            f.write("mine")
        self.refused("", "Backups could not be set up.")
        self.assertEqual(os.listdir(self.repo), ["letter.txt"])
        os.makedirs(os.path.join(self.repo, "keys", "k"))
        # Now it holds part of a backup, and restic is not even started.
        self.script("restic", f'touch "{self.tmp}/started"')
        self.refused("", "That folder holds part of a backup, so it was not touched.")
        self.assertFalse(os.path.exists(os.path.join(self.tmp, "started")))


@unittest.skipUnless(RESTIC, "needs a real restic (set NIZHO_RESTIC)")
class RealRestic(Env):
    def setUp(self):
        super().setUp()
        os.environ["NIZHO_RESTIC"] = RESTIC
        os.makedirs(os.path.join(self.home, "Documents"))
        with open(os.path.join(self.home, "Documents", "report.txt"), "w") as f:
            f.write("quarterly numbers\n")
        os.makedirs(os.path.join(self.home, ".cache", "junk"))
        with open(os.path.join(self.home, ".cache", "junk", "big.bin"), "w") as f:
            f.write("cache")
        self.repo = os.path.join(self.drive, "nizho-backup")

    def test_round_trip(self):
        code, out, err = self.run_cli("setup", "--to", self.repo)
        self.assertEqual(code, 0, err)
        with open(nb.key_path()) as kf:
            key = kf.read().strip()
        self.assertIn(key, out, "the recovery key is shown once")
        self.assertEqual(oct(os.stat(nb.key_path()).st_mode & 0o777), "0o600")
        code, _, err = self.run_cli("now")
        self.assertEqual(code, 0, err)
        code, out, _ = self.run_cli("list")
        self.assertEqual(len(out.strip().splitlines()), 1)
        _, out, _ = self.run_cli("status", "--json")
        info = json.loads(out)
        self.assertTrue(info["connected"])
        self.assertEqual(info["text"], "Last backup: just now.")
        # lose the file, then get it back without touching anything else
        os.remove(os.path.join(self.home, "Documents", "report.txt"))
        target = os.path.join(self.tmp, "restored")
        code, out, err = self.run_cli("restore", "Documents/report.txt", "--to", target)
        self.assertEqual(code, 0, err)
        exact = os.path.join(target, "Documents", "report.txt")
        self.assertIn("Restored to " + exact, out, "the message names the exact restored file")
        self.assertTrue(os.path.isfile(exact))
        found = []
        for root, _, files in os.walk(target):
            found += [os.path.join(root, f) for f in files]
        self.assertEqual(found, [exact], "only the restored file is left, no staging folders")
        with open(found[0]) as rf:
            self.assertEqual(rf.read(), "quarterly numbers\n")
        self.assertFalse(os.path.exists(os.path.join(self.home, "Documents", "report.txt")),
                         "restore does not write into the home folder")
        # caches are not backed up
        ls = subprocess.run([RESTIC, "-r", self.repo, "--password-file", nb.key_path(), "ls", "latest"],
                            capture_output=True, text=True).stdout
        self.assertNotIn("big.bin", ls)
        self.assertIn("report.txt", ls)
        # restore refuses a non-empty folder
        code, _, err = self.run_cli("restore", "Documents", "--to", target)
        self.assertEqual(code, 1)
        self.assertIn("not empty", err)

    def test_restore_works_whichever_name_the_home_folder_had(self):
        # On Nizho /home is a link to /var/home: a backup made as one name must restore as the other.
        link = os.path.join(self.tmp, "linked-home")
        os.symlink(self.home, link)
        code, _, err = self.run_cli("setup", "--to", self.repo)
        self.assertEqual(code, 0, err)
        for made_as, restored_as in ((link, self.home), (self.home, link)):
            with self.subTest(made_as=made_as):
                os.environ["HOME"] = made_as
                code, _, err = self.run_cli("now")
                self.assertEqual(code, 0, err)
                os.environ["HOME"] = restored_as
                target = os.path.join(self.tmp, "restored-" + os.path.basename(made_as))
                code, out, err = self.run_cli("restore", "Documents/report.txt", "--to", target)
                self.assertEqual(code, 0, err)
                with open(os.path.join(target, "Documents", "report.txt")) as rf:
                    self.assertEqual(rf.read(), "quarterly numbers\n")
        os.environ["HOME"] = self.home

    def test_restore_several_items_into_one_empty_folder(self):
        with open(os.path.join(self.home, "Documents", "notes.txt"), "w") as f:
            f.write("notes\n")
        os.makedirs(os.path.join(self.home, "Pictures"))
        with open(os.path.join(self.home, "Pictures", "cat.png"), "w") as f:
            f.write("png\n")
        self.run_cli("setup", "--to", self.repo)
        code, _, err = self.run_cli("now")
        self.assertEqual(code, 0, err)
        target = os.path.join(self.tmp, "several")
        code, out, err = self.run_cli("restore", "Documents/report.txt", "Pictures", "--to", target)
        self.assertEqual(code, 0, err)
        self.assertTrue(os.path.isfile(os.path.join(target, "Documents", "report.txt")))
        self.assertTrue(os.path.isfile(os.path.join(target, "Pictures", "cat.png")))
        self.assertFalse(os.path.exists(os.path.join(target, "Documents", "notes.txt")), "only what was asked")
        self.assertEqual(out.count("Restored to "), 2)
        # one missing item restores nothing, so the folder stays empty for another try
        empty = os.path.join(self.tmp, "partial")
        code, _, err = self.run_cli("restore", "Documents/report.txt", "Documents/gone.txt", "--to", empty)
        self.assertEqual(code, 1)
        self.assertIn("gone.txt was not found", err)
        self.assertEqual(os.listdir(empty), [])
        # an item inside another one is refused before anything runs
        code, _, err = self.run_cli("restore", "Documents", "Documents/report.txt", "--to", os.path.join(self.tmp, "x"))
        self.assertEqual(code, 1)
        self.assertIn("is inside", err)

    def test_repository_is_unreadable_without_the_key(self):
        self.run_cli("setup", "--to", self.repo)
        self.run_cli("now")
        wrong = os.path.join(self.tmp, "wrong.key")
        with open(wrong, "w") as wf:
            wf.write("not the key\n")
        p = subprocess.run([RESTIC, "-r", self.repo, "--password-file", wrong, "snapshots"],
                           capture_output=True, text=True)
        self.assertNotEqual(p.returncode, 0)
        raw = b""
        for root, _, files in os.walk(self.repo):
            for f in files:
                with open(os.path.join(root, f), "rb") as fh:
                    raw += fh.read()
        self.assertNotIn(b"quarterly numbers", raw, "file contents are not stored in the clear")
        self.assertNotIn(b"report.txt", raw, "file names are not stored in the clear")

    def test_restoring_a_folder_and_a_missing_name(self):
        os.makedirs(os.path.join(self.home, "Pictures", "trip"))
        with open(os.path.join(self.home, "Pictures", "trip", "a.txt"), "w") as f:
            f.write("a")
        self.run_cli("setup", "--to", self.repo)
        self.run_cli("now")
        target = os.path.join(self.tmp, "r2")
        code, _, err = self.run_cli("restore", "Pictures/trip", "--to", target)
        self.assertEqual(code, 0, err)
        self.assertTrue(os.path.isfile(os.path.join(target, "Pictures", "trip", "a.txt")))
        code, _, err = self.run_cli("restore", "Nothing/here.txt", "--to", os.path.join(self.tmp, "r3"))
        self.assertEqual(code, 1)
        self.assertIn("was not found", err)
        code, _, err = self.run_cli("restore", ".", "--to", os.path.join(self.tmp, "r4"))
        self.assertEqual(code, 1)
        self.assertIn("not the whole home folder", err)

    def test_unreadable_file_still_counts_but_says_so(self):
        if os.geteuid() == 0:
            self.skipTest("root can read everything")
        self.run_cli("setup", "--to", self.repo)
        secret = os.path.join(self.home, "Documents", "locked.txt")
        with open(secret, "w") as f:
            f.write("x")
        os.chmod(secret, 0)
        code, _, err = self.run_cli("now")
        self.assertEqual(code, 0, err)
        self.assertIn("some files could not be read", err)
        _, out, _ = self.run_cli("status", "--json")
        info = json.loads(out)
        self.assertIsNotNone(info["last_ok"])
        self.assertEqual(info["text"], "Last backup: just now. Some files were not saved.")
        self.assertEqual(info["unsaved"], {"count": 1, "items": [["Documents/locked.txt", "permission denied"]],
                                           "text": "1 file or folder could not be read, so it is not in this backup. The next backup tries it again."})
        folder = os.path.join(self.home, "Documents", "ab & c")
        os.makedirs(folder)
        os.chmod(folder, 0)
        self.assertEqual(self.run_cli("now")[0], 0)
        out = self.run_cli("status", "--detail")[1]
        self.assertIn("2 files or folders could not be read", out)
        self.assertIn("\n  Documents/ab & c", out)  # restic 0.16 gives no reason for a folder
        self.assertNotIn("locked.txt", self.run_cli("status")[1])
        # A later failure does not make the backup before it look complete.
        os.rename(nb.key_path(), nb.key_path() + ".away")
        self.assertEqual(self.run_cli("now")[0], 1)
        self.assertIn("Some files were not saved. The latest backup failed.", self.run_cli("status")[1])
        os.rename(nb.key_path() + ".away", nb.key_path())
        os.chmod(folder, 0o700)
        os.chmod(secret, 0o600)
        self.assertEqual(self.run_cli("now")[0], 0)
        self.assertEqual(self.run_cli("status")[1].strip(), "Last backup: just now.")
        self.assertEqual(len(self.run_cli("list")[1].strip().splitlines()), 3)

    def test_real_failures_give_their_reason_and_the_old_backup_stays_usable(self):
        self.assertEqual(self.run_cli("setup", "--to", self.repo)[0], 0)
        self.assertEqual(self.run_cli("now")[0], 0)

        def reason():
            self.assertEqual(self.run_cli("now")[0], 1)
            return json.loads(self.run_cli("status", "--json")[1])["problem"]["kind"]

        with open(nb.key_path()) as f:
            key = f.read()
        os.rename(nb.key_path(), nb.key_path() + ".away")
        self.assertEqual(reason(), "nokey")
        with open(nb.key_path(), "w") as f:
            f.write("another key\n")
        self.assertEqual(reason(), "key")
        with open(nb.key_path(), "w") as f:
            f.write(key)
        os.rename(self.repo, self.repo + "-away")
        self.assertEqual(reason(), "missing")
        os.rename(self.repo + "-away", self.repo)
        if os.geteuid() != 0:
            os.chmod(os.path.join(self.repo, "locks"), 0o500)
            self.assertEqual(reason(), "denied")
            os.chmod(os.path.join(self.repo, "locks"), 0o700)
        whole = os.path.join(self.tmp, "whole")
        shutil.copytree(self.repo, whole)
        for name in os.listdir(os.path.join(self.repo, "snapshots")):
            path = os.path.join(self.repo, "snapshots", name)
            os.chmod(path, 0o600)
            with open(path, "w") as f:
                f.write("garbage")
        shutil.rmtree(os.path.expanduser("~/.cache/restic"), ignore_errors=True)
        self.assertEqual(reason(), "damaged")
        shutil.rmtree(self.repo)
        os.rename(whole, self.repo)
        target = os.path.join(self.tmp, "back")
        self.assertEqual(self.run_cli("restore", "Documents/report.txt", "--to", target)[0], 0)
        self.assertEqual(self.run_cli("now")[0], 0)
        self.assertEqual(self.run_cli("status")[1].strip(), "Last backup: just now.")

    @unittest.skipUnless(BOX, "needs bubblewrap, for a small drive and a read-only one")
    def test_a_full_drive_and_a_read_only_one(self):
        code = subprocess.run(BOX + ["--ro-bind", HERE, "/tool", "--ro-bind", RESTIC, "/restic", "--dir", "/home/u",
                                     "--size", str(24 << 20), "--tmpfs", "/drive", "--clearenv", "--setenv", "HOME", "/home/u",
                                     "--setenv", "PATH", "/usr/bin", "--setenv", "NIZHO_RESTIC", "/restic",
                                     "bash", "-euc", """
            fails() { if /tool/nizho-backup now --quiet; then exit 9; fi; /tool/nizho-backup status --json | tee -a /home/u/said | grep -q "\\"kind\\": \\"$1\\""; }
            echo "quarterly numbers" >/home/u/report.txt
            head -c 24M /dev/zero >/drive/fill 2>/dev/null || true
            if /tool/nizho-backup setup --to /drive/b 2>/home/u/err; then exit 7; fi
            grep -q "That drive is full." /home/u/err; [ -z "$(ls -A /drive/b)" ]; rm /drive/fill
            /tool/nizho-backup setup --to /drive/b >/dev/null
            /tool/nizho-backup now >/dev/null
            head -c 40M /dev/urandom >/home/u/film
            fails full
            rm /home/u/film
            /tool/nizho-backup restore report.txt --to /home/u/back >/dev/null
            cmp /home/u/report.txt /home/u/back/report.txt
            /tool/nizho-backup now >/dev/null
            if /tool/nizho-backup status --json | grep problem; then exit 8; fi
        """], capture_output=True, text=True, stdin=subprocess.DEVNULL)
        self.assertEqual(code.returncode, 0, code)
        os.makedirs(self.repo)
        nb.save_config({"repo": self.repo, "paths": [self.home]})
        open(os.path.join(self.repo, "config"), "w").close()
        began = time.monotonic()
        subprocess.run(BOX + ["--bind", self.tmp, self.tmp, "--ro-bind", self.drive, self.drive, "--ro-bind", HERE, "/tool",
                              "/tool/nizho-backup", "now"], capture_output=True, env=dict(os.environ, NIZHO_RESTIC="/bin/true"))
        self.assertEqual(json.loads(self.run_cli("status", "--json")[1])["problem"]["kind"], "readonly")
        self.assertLess(time.monotonic() - began, 10, "restic itself would try for 15 minutes")

    def test_drive_unplugged_during_quiet_run_stays_quiet_and_unmarked(self):
        self.run_cli("setup", "--to", self.repo)
        fake = os.path.join(self.tmp, "fake-restic")
        with open(fake, "w") as f:
            f.write('#!/bin/sh\nrm -rf "$RESTIC_REPOSITORY"\necho boom >&2\nexit 1\n')
        os.chmod(fake, 0o755)
        os.environ["NIZHO_RESTIC"] = fake
        self.assertEqual(self.run_cli("now", "--quiet"), (0, "", ""))
        self.assertIsNone(nb.load_config().get("last_ok"))
        code, _, err = self.run_cli("now")
        self.assertEqual(code, 1, "without --quiet an unplugged drive is still reported")

    def test_restoring_names_with_pattern_characters(self):
        names = ["trip [2020]", "what?", "star*", "back\\slash", "-rf"]
        for n in names:
            os.makedirs(os.path.join(self.home, "Pictures", n))
            with open(os.path.join(self.home, "Pictures", n, "a.txt"), "w") as f:
                f.write("in " + n)
        self.run_cli("setup", "--to", self.repo)
        self.run_cli("now")
        for i, n in enumerate(names):
            target = os.path.join(self.tmp, "r%d" % i)
            code, _, err = self.run_cli("restore", "Pictures/" + n, "--to", target)
            self.assertEqual(code, 0, (n, err))
            with open(os.path.join(target, "Pictures", n, "a.txt")) as f:
                self.assertEqual(f.read(), "in " + n)
        target = os.path.join(self.tmp, "only")
        self.assertEqual(self.run_cli("restore", "Pictures/trip [2020]", "--to", target)[0], 0)
        self.assertFalse(os.path.exists(os.path.join(target, "Pictures", "what?")))

    def test_a_backup_from_before_a_new_installation_can_be_opened(self):
        self.assertEqual(self.run_cli("setup", "--to", self.repo)[0], 0)
        self.assertEqual(self.run_cli("now")[0], 0)
        with open(nb.key_path()) as f:
            key = f.read().strip()

        def contents():
            return {os.path.relpath(os.path.join(root, n), self.repo): (os.stat(os.path.join(root, n)).st_size, os.stat(os.path.join(root, n)).st_mtime_ns)
                    for root, _, names in os.walk(self.repo) for n in names}

        def type_key(text):
            with mock.patch("sys.stdin", io.StringIO(text + "\n")):
                return self.run_cli("open", "--from", self.repo)

        # A new installation: another account name, nothing of the old settings.
        self.home = os.path.join(self.tmp, "newname")
        os.makedirs(self.home)
        os.environ["HOME"] = self.home
        os.environ["XDG_CONFIG_HOME"] = os.path.join(self.home, ".config")
        before = contents()
        code, _, err = self.run_cli("setup", "--to", self.repo)
        self.assertEqual((code, "already holds a backup" in err), (4, True))
        self.assertEqual(type_key("")[0], 5)
        code, _, err = type_key("not the key")
        self.assertEqual((code, "That key does not open this backup." in err), (5, True))
        self.assertIsNone(nb.load_config())
        self.assertEqual([n for n in os.listdir(nb.config_dir()) if "key" in n], [], "a wrong key is not kept")
        # The key of another backup is not overwritten.
        with open(nb.key_path(), "w") as f:
            f.write("precious\n")
        code, _, err = type_key(key)
        self.assertEqual((code, "Another recovery key" in err), (1, True))
        with open(nb.key_path()) as f:
            self.assertEqual(f.read(), "precious\n")
        os.unlink(nb.key_path())
        code, out, err = type_key("  " + key)
        self.assertEqual(code, 0, err)
        self.assertIn("It holds 1 saved copy.", out)
        self.assertNotIn(key, out + err)
        self.assertEqual(contents(), before, "opening writes nothing to the drive")
        self.assertEqual(oct(os.stat(nb.key_path()).st_mode & 0o777), "0o600")
        self.assertEqual(self.run_cli("status")[1].strip(), "No backup from this computer yet. The drive holds earlier copies.")
        target = os.path.join(self.tmp, "from-before")
        self.assertEqual(self.run_cli("restore", "Documents/report.txt", "--to", target)[0], 0)
        with open(os.path.join(target, "Documents", "report.txt")) as f:
            self.assertEqual(f.read(), "quarterly numbers\n")
        # New backups are added; tidying up keeps the old one.
        with open(os.path.join(self.home, "new.txt"), "w") as f:
            f.write("new")
        self.assertEqual(self.run_cli("now")[0], 0)
        self.assertEqual(self.run_cli("tidy")[0], 0)
        self.assertEqual(len(self.run_cli("list")[1].splitlines()), 2)
        self.assertEqual([e["name"] for e in json.loads(self.run_cli("ls", "--json")[1]) if e["name"] != ".config"], ["new.txt"])

    def test_a_lost_settings_file_needs_no_key_when_the_key_is_still_here(self):
        self.run_cli("setup", "--to", self.repo)
        os.unlink(nb.config_path())
        with mock.patch("sys.stdin", io.StringIO("")):
            self.assertEqual(self.run_cli("open", "--from", self.repo)[0], 0)
        self.assertEqual(self.run_cli("status")[1].strip(), "No backup has finished yet.")
        self.assertEqual(self.run_cli("now")[0], 0)

    def on_this_drive(self, body):
        """A stand-in that does something first and is then the real restic, under the same process number."""
        path = os.path.join(self.tmp, "restic-too")
        with open(path, "w") as f:
            f.write(f'#!/bin/bash\n{body}\nexec "{RESTIC}" "$@"\n')
        os.chmod(path, 0o755)
        os.environ["NIZHO_RESTIC"] = path

    def test_another_backup_made_in_the_same_folder_meanwhile_is_left_alone(self):
        self.on_this_drive(f"""[ "$1" = init ] && RESTIC_REPOSITORY="{self.repo}" RESTIC_PASSWORD_FILE= RESTIC_PASSWORD=theirs "{RESTIC}" init >/dev/null""")
        code, _, err = self.run_cli("setup", "--to", self.repo)
        self.assertEqual((code, "already holds a backup" in err), (4, True), err)
        theirs = subprocess.run([RESTIC, "-r", self.repo, "check"], env=dict(os.environ, RESTIC_PASSWORD="theirs"), capture_output=True, text=True)
        self.assertEqual(theirs.returncode, 0, theirs)
        self.assertEqual(len(os.listdir(os.path.join(self.repo, "keys"))), 1, "no second key in their backup")
        self.assertEqual(sorted(os.listdir(self.repo)), ["config", "data", "index", "keys", "locks", "snapshots"])
        self.assertEqual((nb.load_config(), os.path.exists(nb.key_path())), (None, False))

    def test_a_folder_of_yours_put_there_meanwhile_is_left_alone(self):
        self.on_this_drive(f"""[ "$1" = init ] && mkdir -p "{self.repo}/index" && echo mine >"{self.repo}/index/letter.txt" """)
        code, _, err = self.run_cli("setup", "--to", self.repo)
        self.assertEqual((code, "That folder already holds other files. Choose another folder." in err), (1, True), err)
        self.assertEqual([os.listdir(self.repo), os.listdir(os.path.join(self.repo, "index"))], [["index"], ["letter.txt"]])

    def lock_of(self, *args, stop=True):
        """Starts restic and waits until its lock is there."""
        locks = os.path.join(self.repo, "locks")
        env = dict(os.environ, RESTIC_REPOSITORY=self.repo, RESTIC_PASSWORD_FILE=nb.key_path())
        p = subprocess.Popen(args, env=env, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, start_new_session=True)
        while not any("tmp" not in n for n in os.listdir(locks)):
            self.assertIsNone(p.poll(), "it ended without a lock")
            time.sleep(0.005)
        os.killpg(p.pid, signal.SIGSTOP)
        self.addCleanup(lambda: p.poll() is None and os.killpg(p.pid, signal.SIGKILL))
        return p, locks

    def test_a_lock_of_our_own_cut_off_backup_is_taken_away_and_one_in_use_stays(self):
        self.run_cli("setup", "--to", self.repo)
        self.assertEqual(self.run_cli("now")[0], 0)
        for n in range(300):
            with open(os.path.join(self.home, f"more{n}"), "w") as f:
                f.write(str(n) * 9000)
        ours, locks = self.lock_of(os.path.join(HERE, "nizho-backup"), "now")
        self.assertEqual(self.run_cli("tidy")[0], 1, "it still runs")
        with open(os.path.join(nb.runs_dir(), os.listdir(nb.runs_dir())[0])) as f:
            restic = json.load(f)["pid"]
        os.killpg(ours.pid, signal.SIGKILL)
        ours.wait()
        for _ in range(2000):       # restic, a child of ours, ends a moment after it is told to
            if not nb.process_start(restic):
                break
            time.sleep(0.005)
        self.assertEqual(len(os.listdir(locks)), 1)
        self.assertEqual(self.run_cli("tidy")[0], 0)
        self.assertEqual(os.listdir(locks), [])
        self.assertEqual(self.run_cli("now")[0], 0)
        self.assertEqual(self.run_cli("status")[1].strip(), "Last backup: just now.")

    def test_a_lock_that_is_not_ours_is_never_taken_away(self):
        # Another computer with the same name looks just like this: its process number does not run here.
        self.run_cli("setup", "--to", self.repo)
        self.assertEqual(self.run_cli("now")[0], 0)
        other, locks = self.lock_of(RESTIC, "check")
        os.killpg(other.pid, signal.SIGKILL)
        other.wait()
        before = os.listdir(locks)
        self.assertEqual(self.run_cli("now")[0], 1)
        self.assertIn("A backup may be running on this drive.", self.run_cli("status")[1])
        self.assertEqual(self.run_cli("tidy")[0], 1)
        self.assertEqual(os.listdir(locks), before)

    def killed_lock(self, *command):
        other, locks = self.lock_of(RESTIC, *command)
        os.killpg(other.pid, signal.SIGKILL)
        other.wait()
        return locks

    def test_a_lock_that_nobody_renews_can_be_removed_after_a_while(self):
        self.run_cli("setup", "--to", self.repo)
        self.assertEqual(self.run_cli("now")[0], 0)
        locks = self.killed_lock("check")
        now = 1000.0
        with mock.patch.object(nb, "awake", lambda: now, create=True):
            self.assertEqual(self.run_cli("now")[0], 1)
            self.assertIn("A backup may be running on this drive.", self.run_cli("status")[1])
            now += 600
            code, _, err = self.run_cli("unlock")
            self.assertEqual((code, len(os.listdir(locks))), (1, 1), "too early")
            self.assertNotIn("lock_left", json.loads(self.run_cli("status", "--json")[1]))
            now += 100
            info = json.loads(self.run_cli("status", "--json")[1])
            self.assertTrue(info["lock_left"])
            self.assertRegex(info["problem"]["text"], r"^Another backup on this drive did not finish\. It last ran on \d+ [A-Z][a-z]+ at \d\d:\d\d\.")
            self.assertEqual(len(os.listdir(locks)), 1, "never by itself")
            # Someone renews it at the last moment: it lives, and nothing is removed.
            old = os.listdir(locks)[0]
            os.rename(os.path.join(locks, old), os.path.join(locks, "a" * 64))
            code, _, err = self.run_cli("unlock")
            self.assertEqual((code, "still running or has just finished" in err, os.listdir(locks)), (1, True, ["a" * 64]))
            self.assertNotIn("lock_left", json.loads(self.run_cli("status", "--json")[1]), "it is watched anew")
            os.rename(os.path.join(locks, "a" * 64), os.path.join(locks, old))
            self.run_cli("status")
            now += 700
            self.assertEqual(self.run_cli("unlock")[0], 0)
            self.assertEqual(os.listdir(locks), [])
            self.assertIn("It no longer is. Press Back up now.", self.run_cli("status")[1])
            self.assertEqual(self.run_cli("now")[0], 0)
        self.assertEqual(self.run_cli("status")[1].strip(), "Last backup: just now.")
        self.assertFalse(os.path.exists(os.path.join(nb.config_dir(), "backup.lockseen")))

    def test_a_lock_that_stops_only_the_tidying_is_told_too_and_a_restart_starts_the_wait_anew(self):
        self.run_cli("setup", "--to", self.repo)
        self.assertEqual(self.run_cli("now")[0], 0)
        for n in range(300):
            with open(os.path.join(self.home, f"more{n}"), "w") as f:
                f.write(str(n) * 9000)
        self.killed_lock("backup", self.home)
        now = 1000.0
        with mock.patch.object(nb, "awake", lambda: now, create=True):
            self.assertEqual(self.run_cli("now", "--quiet")[0], 0)
            self.assertEqual(self.run_cli("tidy", "--scheduled")[0], 1)
            now += 700
            with mock.patch.object(nb, "boot_id", lambda: "another"):
                self.assertNotIn("lock_left", json.loads(self.run_cli("status", "--json")[1]))
                now += 700
                self.assertIn("Another backup on this drive did not finish.", self.run_cli("status")[1])

    @unittest.skipUnless(BOX, "needs bubblewrap, for a small drive")
    def test_a_full_drive_is_tidied_by_the_usual_rule_and_the_backup_tried_again(self):
        script = """
            cd /home/u; r() { RESTIC_PASSWORD_FILE=.config/nizho/backup.key /restic -q -r /drive/b "$@"; }
            nizho-backup setup --to /drive/b >/dev/null
            own() { python3 -c 'import json; print(json.load(open("/home/u/.config/nizho/backup.json"))["id"])'; }
            echo 0 >f; nizho-backup now >/dev/null
            head -c 5000000 /dev/urandom >f; r backup --host nizho-00000000000000ff --tag nizho --time "2026-12-01 08:00:00" /home/u
            for h in 09 10 11; do head -c 6000000 /dev/urandom >f; r backup --host "$(own)" --tag nizho --time "2026-12-01 $h:00:00" /home/u; done
            head -c 6000000 /dev/urandom >f
            FILL
            code=0; nizho-backup now 2>err || code=$?
            echo "code $code"; nizho-backup status; r --no-lock snapshots --json | python3 -c '
import json,sys
for s in json.load(sys.stdin): print("copy", s["hostname"][-2:] == "ff", s["time"][5:13])'
            r --no-lock check >/dev/null 2>&1 && echo "check ok"
            code=0; nizho-backup now 2>err || code=$?; echo "again $code"
        """
        def run(fill):
            done = subprocess.run(BOX + ["--ro-bind", HERE, "/tool", "--ro-bind", RESTIC, "/restic", "--dir", "/home/u",
                                         "--size", str(26 << 20), "--tmpfs", "/drive", "--clearenv", "--setenv", "HOME", "/home/u", "--setenv", "LANG", "C.UTF-8",
                                         "--setenv", "PATH", "/tool:/usr/bin", "--setenv", "NIZHO_RESTIC", "/restic", "bash", "-euc", script.replace("FILL", fill)],
                                  capture_output=True, text=True, stdin=subprocess.DEVNULL, timeout=100)
            self.assertEqual(done.returncode, 0, done.stderr[-600:] + done.stdout)
            return done.stdout
        out = run(":")
        self.assertIn("code 0", out)
        self.assertIn("Last backup: just now.", out)
        self.assertNotIn("copy False 12-01T10", out, "the rule keeps the oldest and the last of that day")
        self.assertEqual(out.count("copy "), 5, "that one went and nothing else: " + out)
        self.assertIn("copy True 12-01T08", out)
        self.assertIn("copy False 12-01T11", out)
        self.assertIn("check ok", out)
        # Not a byte left: even tidying needs a little room.
        out = run("cat /dev/zero >/drive/fill 2>/dev/null || true")
        self.assertIn("code 1", out)
        self.assertIn("The backup drive is so full that older copies cannot be removed either. Delete other files from it", out)
        self.assertIn("copy False 12-01T10", out, "nothing was removed")

    @unittest.skipUnless(BOX, "needs bubblewrap, for a small drive")
    def test_a_backup_that_did_not_fit_leaves_no_half_written_data(self):
        done = subprocess.run(BOX + ["--ro-bind", HERE, "/tool", "--ro-bind", RESTIC, "/restic", "--dir", "/home/u",
                                     "--size", str(30 << 20), "--tmpfs", "/drive", "--clearenv", "--setenv", "HOME", "/home/u",
                                     "--setenv", "PATH", "/tool:/usr/bin", "--setenv", "NIZHO_RESTIC", "/restic", "bash", "-euc", """
            cd /home/u; used() { du -sm /drive | cut -f1; }
            nizho-backup setup --to /drive/b >/dev/null; head -c 3000000 /dev/urandom >small; nizho-backup now >/dev/null; echo "first $(used)"
            head -c 45000000 /dev/urandom >big; code=0; nizho-backup now 2>/dev/null || code=$?; echo "code $code"; echo "failed $(used)"
            nizho-backup status | tail -1; rm big; nizho-backup now >/dev/null; echo "after $(used)"
            nizho-backup list | wc -l
        """], capture_output=True, text=True, stdin=subprocess.DEVNULL, timeout=100)
        self.assertEqual(done.returncode, 0, done)
        at = dict(line.split() for line in done.stdout.splitlines() if len(line.split()) == 2)
        self.assertEqual(at["code"], "1")
        self.assertIn("The backup drive is full.", done.stdout)
        self.assertLessEqual(int(at["failed"]), int(at["first"]) + 1, done.stdout)
        self.assertLessEqual(int(at["after"]), int(at["first"]) + 1, done.stdout)

    def whole_folder(self):
        top = os.path.join(self.home, "Work")
        os.makedirs(os.path.join(top, "locked"))
        for name, text in (("a.txt", "a"), ("locked/r.txt", "r"), ("odd: name.txt", "odd")):
            with open(os.path.join(top, name), "w") as f:
                f.write(text)
        os.symlink("a.txt", os.path.join(top, "link"))
        os.symlink("/nowhere", os.path.join(top, "dangling"))
        os.setxattr(os.path.join(top, "a.txt"), "user.note", b"hi")
        os.utime(os.path.join(top, "a.txt"), (978300000, 978300000))
        os.chmod(os.path.join(top, "locked", "r.txt"), 0o400)
        os.chmod(os.path.join(top, "locked"), 0o500)
        self.addCleanup(lambda: [os.chmod(r, 0o700) for r, _, _ in os.walk(self.tmp) if not os.path.islink(r)])
        return top

    def look(self, top):
        """Everything one can see of a folder: names, kinds, rights, owners, times, links, contents, attributes."""
        out = {}
        for root, dirs, files in os.walk(top):
            for p in [root] + [os.path.join(root, n) for n in dirs + files]:
                st = os.lstat(p)
                link = os.path.islink(p)
                out[os.path.relpath(p, top)] = (oct(st.st_mode), st.st_uid, st.st_gid, st.st_mtime_ns if not link else 0, os.readlink(p) if link else "",
                                                open(p, "rb").read() if os.path.isfile(p) and not link else b"", os.listxattr(p, follow_symlinks=False))
        return out

    @unittest.skipUnless(BOX, "needs bubblewrap, for a read-only drive")
    def test_a_whole_folder_comes_back_from_a_read_only_drive_as_it_was(self):
        def run(bind, *args):
            done = subprocess.run(BOX + ["--ro-bind", HERE, "/tool", "--ro-bind", RESTIC, "/restic", "--bind", self.home, "/home/u",
                                         bind, self.drive, "/drive", "--clearenv", "--setenv", "HOME", "/home/u", "--setenv", "PATH", "/usr/bin",
                                         "--setenv", "NIZHO_RESTIC", "/restic", "/tool/nizho-backup"] + list(args),
                                  capture_output=True, text=True, stdin=subprocess.DEVNULL, timeout=60)
            self.assertEqual(done.returncode, 0, done)
        before = self.look(self.whole_folder())
        run("--bind", "setup", "--to", "/drive/b")
        run("--bind", "now")
        run("--ro-bind", "restore", "Work", "--to", "/home/u/back")
        self.assertEqual(self.look(os.path.join(self.home, "back", "Work")), before)
        # A folder that is itself read-only.
        run("--ro-bind", "restore", "Work/locked", "--to", "/home/u/back2")
        self.assertEqual(os.listdir(os.path.join(self.home, "back2")), ["Work"], "no working folder is left")
        self.assertEqual(self.look(os.path.join(self.home, "back2", "Work", "locked")), self.look(os.path.join(self.home, "Work", "locked")))

    def test_what_cannot_be_read_is_named_and_the_rest_comes_back(self):
        top = self.whole_folder()
        self.run_cli("setup", "--to", self.repo)
        self.assertEqual(self.run_cli("now")[0], 0)
        packs = {os.path.join(r, n) for r, _, names in os.walk(os.path.join(self.repo, "data")) for n in names}
        with open(os.path.join(top, "film: one.bin"), "wb") as f:
            f.write(os.urandom(3000000))
        self.assertEqual(self.run_cli("now")[0], 0)
        new = max(({os.path.join(r, n) for r, _, names in os.walk(os.path.join(self.repo, "data")) for n in names} - packs), key=os.path.getsize)
        os.chmod(new, 0o600)
        with open(new, "r+b") as f:
            f.seek(1000000)
            f.write(b"XXXX")
        target = os.path.join(self.tmp, "back")
        code, _, err = self.run_cli("restore", "Work", "--to", target)
        self.assertEqual(code, 1)
        self.assertIn("Not everything came back. 1 file or folder is missing: Work/film: one.bin. Part of the backup could not be read.", err)
        self.assertEqual(sorted(os.listdir(target)), ["Missing files.txt", "Work"])
        with open(os.path.join(target, "Missing files.txt")) as f:
            self.assertIn("Work/film: one.bin", f.read().splitlines())
        got = os.path.join(target, "Work")
        self.assertFalse(os.path.exists(os.path.join(got, "film: one.bin")), "a broken file is not put there as if it were whole")
        self.assertEqual(sorted(os.listdir(got)), ["a.txt", "dangling", "link", "locked", "odd: name.txt"])
        # Only that file: nothing at all, and the folder stays empty.
        target = os.path.join(self.tmp, "back2")
        code, _, err = self.run_cli("restore", "Work/film: one.bin", "--to", target)
        self.assertEqual((code, "Nothing came back." in err, os.listdir(target)), (1, True, []), err)

    def test_a_damaged_small_file_is_named_too(self):
        """It is one piece in the backup, so restic never makes the file; the name can only come from the backup."""
        folder = os.path.join(self.home, "Work")
        os.makedirs(folder)
        self.run_cli("setup", "--to", self.repo)
        self.assertEqual(self.run_cli("now")[0], 0)
        packs = {os.path.join(r, n) for r, _, names in os.walk(os.path.join(self.repo, "data")) for n in names}
        for name in ("plan: one: two.bin", "good.txt"):
            with open(os.path.join(folder, name), "wb") as f:
                f.write(os.urandom(200000) if "plan" in name else b"good")
        self.assertEqual(self.run_cli("now")[0], 0)
        new = max(({os.path.join(r, n) for r, _, names in os.walk(os.path.join(self.repo, "data")) for n in names} - packs), key=os.path.getsize)
        os.chmod(new, 0o600)
        with open(new, "r+b") as f:
            f.seek(100000)
            f.write(b"XXXX")
        code, _, err = self.run_cli("restore", "Work", "--to", os.path.join(self.tmp, "back"))
        self.assertEqual(code, 1)
        self.assertIn("1 file or folder is missing: Work/plan: one: two.bin.", err)

    def test_a_damaged_file_is_not_replaced_by_another_of_the_same_name(self):
        self.run_cli("setup", "--to", self.repo)
        self.assertEqual(self.run_cli("now")[0], 0)
        packs = {os.path.join(r, n) for r, _, names in os.walk(os.path.join(self.repo, "data")) for n in names}
        with open(os.path.join(self.home, "report.txt"), "wb") as f:
            f.write(os.urandom(3000000))
        self.assertEqual(self.run_cli("now")[0], 0)
        new = max(({os.path.join(r, n) for r, _, names in os.walk(os.path.join(self.repo, "data")) for n in names} - packs), key=os.path.getsize)
        os.chmod(new, 0o600)
        with open(new, "r+b") as f:
            f.seek(1000000)
            f.write(b"XXXX")
        target = os.path.join(self.tmp, "back")
        code, _, err = self.run_cli("restore", "report.txt", "Documents/report.txt", "--to", target)
        self.assertEqual((code, "1 file or folder is missing: report.txt." in err), (1, True), err)
        self.assertEqual(sorted(os.listdir(target)), ["Documents", "Missing files.txt"])
        with open(os.path.join(target, "Documents", "report.txt")) as f:
            self.assertEqual(f.read(), "quarterly numbers\n")

    @unittest.skipUnless(BOX, "needs bubblewrap, for a small disk")
    def test_a_disk_too_small_for_what_comes_back(self):
        done = subprocess.run(BOX + ["--ro-bind", HERE, "/tool", "--ro-bind", RESTIC, "/restic", "--dir", "/home/u",
                                     "--size", str(4 << 20), "--tmpfs", "/small", "--dir", "/drive", "--clearenv", "--setenv", "HOME", "/home/u",
                                     "--setenv", "PATH", "/tool:/usr/bin", "--setenv", "NIZHO_RESTIC", "/restic", "bash", "-uc", """
            cd /home/u; mkdir W; echo little >W/little; head -c 9000000 /dev/urandom >W/big
            nizho-backup setup --to /drive/b >/dev/null; nizho-backup now >/dev/null
            nizho-backup restore W --to /small/x; echo "code $?"; find /small/x -name big; ls -A /small/x
        """], capture_output=True, text=True, stdin=subprocess.DEVNULL, timeout=60)
        self.assertIn("code 1", done.stdout)
        self.assertRegex(done.stderr, r"(Not everything|Nothing) came back\..* W/big")
        self.assertIn("That disk is full. Choose a folder on another disk.", done.stderr)
        self.assertNotIn("/small/x/W/big", done.stdout)
        self.assertNotIn(".nizho-restore", done.stdout)

    def test_nothing_is_restored_into_the_backup_itself(self):
        self.run_cli("setup", "--to", self.repo)
        self.run_cli("now")
        link = os.path.join(self.tmp, "way-in")
        os.symlink(self.repo, link)
        for target in (os.path.join(self.repo, "locks"), os.path.join(self.repo, "new"), link, os.path.join(link, "data", "zz")):
            code, _, err = self.run_cli("restore", "Documents/report.txt", "--to", target)
            self.assertEqual((code, "That folder is part of the backup. Choose another folder." in err), (1, True), err)
        self.assertEqual(sorted(os.listdir(self.repo)), ["config", "data", "index", "keys", "locks", "snapshots"])

    def test_a_note_from_before_a_restart_does_not_fit_a_lock_renewed_after_it(self):
        self.run_cli("setup", "--to", self.repo)
        self.run_cli("now")
        locks = self.killed_lock("check")
        env = dict(os.environ, RESTIC_REPOSITORY=self.repo, RESTIC_PASSWORD_FILE=nb.key_path())
        held = json.loads(subprocess.run([RESTIC, "--no-lock", "cat", "lock", os.listdir(locks)[0]], env=env, capture_output=True).stdout)
        os.makedirs(nb.runs_dir(), exist_ok=True)

        def note():
            with open(os.path.join(nb.runs_dir(), str(held["pid"])), "w") as f:
                json.dump({"pid": held["pid"], "start": "1", "boot": "an earlier one", "machine": nb.machine(), "host": held["hostname"], "when": time.time() - 3600}, f)
        note()
        with mock.patch.object(nb, "started_at", lambda: time.time() - 600, create=True):
            self.assertEqual(self.run_cli("tidy")[0], 1, "another computer renewed it after our run had ended")
            self.assertEqual(len(os.listdir(locks)), 1)
        note()
        with mock.patch.object(nb, "started_at", lambda: time.time() + 60, create=True):
            self.assertEqual(self.run_cli("tidy")[0], 0)

    def computer(self, name):
        """Go to another computer, or to this one after a new installation. The computer's name and the home
        folder's are the same on all of them, as they are when nobody changes them."""
        self.home = os.path.join(self.tmp, "u")
        for old, new in ((self.home, getattr(self, "at", "")), (name, self.home)):
            with contextlib.suppress(FileNotFoundError):
                os.rename(os.path.join(self.tmp, old), os.path.join(self.tmp, new or "none"))
        self.at = name
        os.makedirs(self.home, exist_ok=True)
        os.environ.update(HOME=self.home, XDG_CONFIG_HOME=os.path.join(self.home, ".config"))
        with open(os.path.join(self.tmp, "machine-id"), "w") as f:
            f.write(name + "\n")
        os.environ["NIZHO_BACKUP_MACHINE_ID"] = f.name

    def times(self):
        env = dict(os.environ, RESTIC_PASSWORD=self.key)
        snaps = json.loads(subprocess.run([RESTIC, "-r", self.repo, "snapshots", "--json"], env=env, capture_output=True, text=True).stdout)
        return sorted(x["time"][8:13] for x in snaps)

    def daily(self, name, when):
        """The timer's run of the computer NAME at WHEN."""
        self.computer(name)
        self.on_this_drive(f"""[ "$1" = backup ] && exec "{RESTIC}" "$@" --time "{when}" """)
        for args in (["now", "--quiet", "--scheduled"], ["tidy", "--scheduled"]):
            self.assertEqual(self.run_cli(*args)[0], 0, (name, when, args))

    def start(self, name):
        self.computer(name)
        self.run_cli("setup", "--to", self.repo)
        with open(nb.key_path()) as f:
            self.key = f.read().strip()

    def join(self, name):
        self.computer(name)
        with mock.patch("sys.stdin", io.StringIO(self.key + "\n")):
            code, _, err = self.run_cli("open", "--from", self.repo)
        self.assertEqual(code, 0, err)

    def test_two_computers_of_one_name_do_not_remove_each_others_copies(self):
        self.start("a")
        self.join("b")
        for day in ("01", "02", "03"):
            self.daily("a", f"2026-12-{day} 09:00:00")
            self.daily("b", f"2026-12-{day} 18:00:00")
        self.assertEqual(self.times(), ["01T09", "01T18", "02T09", "02T18", "03T09", "03T18"])
        self.daily("b", "2026-12-03 21:00:00")  # the usual rule goes on for its own copies
        self.assertEqual(self.times(), ["01T09", "01T18", "02T09", "02T18", "03T09", "03T21"])
        # Whose is whose: b gets back its own newest copy, and Settings can name the others.
        seen = json.loads(self.run_cli("snapshots", "--json")[1])
        self.assertEqual([x["other"] for x in seen], [False, True, False, True, False, True])
        self.computer("a")
        self.assertEqual([x["other"] for x in json.loads(self.run_cli("snapshots", "--json")[1])], [True, False, True, False, True, False])
        with open(os.path.join(self.home, "only-a.txt"), "w") as f:
            f.write("a")
        self.daily("a", "2026-12-04 09:00:00")
        self.daily("b", "2026-12-04 10:00:00")
        self.computer("a")
        self.assertIn("only-a.txt", self.run_cli("ls")[1], "the latest is the latest of this computer")

    def test_copies_from_before_a_new_installation_stay(self):
        self.start("old")
        with open(os.path.join(self.home, "thesis.txt"), "w") as f:
            f.write("years of work")
        for day in ("01", "02", "03"):
            self.daily("old", f"2026-12-{day} 09:00:00")
        self.join("new")
        self.assertEqual(self.run_cli("status")[1].strip(), "No backup from this computer yet. The drive holds earlier copies.")
        for when in ("03 20", "04 20", "05 20"):
            self.daily("new", f"2026-12-{when}:00:00")
        self.assertEqual(self.times(), ["01T09", "02T09", "03T09", "03T20", "04T20", "05T20"])
        oldest = json.loads(self.run_cli("snapshots", "--json")[1])[-1]["id"]
        self.assertIn("thesis.txt", self.run_cli("ls", "--snapshot", oldest)[1])

    def test_copies_of_the_version_before_this_one_stay_and_still_count(self):
        self.start("a")
        self.daily("a", "2026-12-01 09:00:00")
        cfg = nb.load_config()
        for name in ("id", "machine"):
            cfg.pop(name, None)
        cfg["last_ok"] = "2026-12-02T10:00:00"
        nb.save_config(cfg)
        env = dict(os.environ, RESTIC_PASSWORD=self.key)
        first = json.loads(self.run_cli("snapshots", "--json")[1])[0]["id"]
        subprocess.run([RESTIC, "-r", self.repo, "forget", first], env=env, capture_output=True, check=True)
        for hour in ("09", "10"):  # as that version made them: no --host, so under the name of the computer
            subprocess.run([RESTIC, "-r", self.repo, "backup", "-q", "--tag", "nizho", "--time", f"2026-12-02 {hour}:00:00", self.home],
                           env=env, capture_output=True, check=True)
        self.assertEqual(json.loads(self.run_cli("status", "--json")[1])["last_ok"], "2026-12-02T10:00:00")
        self.daily("a", "2026-12-02 20:00:00")
        self.assertEqual(self.times(), ["02T09", "02T10", "02T20"], "whose they are is not certain, so they stay")
        self.assertEqual([x["other"] for x in json.loads(self.run_cli("snapshots", "--json")[1])], [False, False, False])

    def test_settings_carried_to_another_computer_are_another_series(self):
        self.start("a")
        for day in ("01", "02"):
            self.daily("a", f"2026-12-{day} 09:00:00")
        shutil.copytree(self.home, os.path.join(self.tmp, "b"))
        for day in ("02", "03"):
            self.daily("b", f"2026-12-{day} 18:00:00")
        self.assertEqual(self.times(), ["01T09", "02T09", "02T18", "03T18"])

    @unittest.skipUnless(BOX, "needs bubblewrap, for a small drive and a read-only one")
    def test_a_file_comes_back_from_a_full_drive(self):
        done = subprocess.run(BOX + ["--ro-bind", HERE, "/tool", "--ro-bind", RESTIC, "/restic", "--dir", "/home/u",
                                     "--size", str(8 << 20), "--tmpfs", "/drive", "--clearenv", "--setenv", "HOME", "/home/u",
                                     "--setenv", "PATH", "/tool:/usr/bin", "--setenv", "NIZHO_RESTIC", "/restic",
                                     "bash", "-euc", """
            echo "quarterly numbers" >/home/u/report.txt
            nizho-backup setup --to /drive/b >/dev/null; nizho-backup now >/dev/null
            cat /dev/zero >/drive/fill 2>/dev/null || true
            [ "$(stat -f -c %a /drive)" = 0 ]
            nizho-backup list; nizho-backup ls | grep report.txt
            nizho-backup restore report.txt --to /home/u/back >/dev/null; cmp /home/u/report.txt /home/u/back/report.txt
            if nizho-backup now 2>/dev/null; then exit 9; fi
            nizho-backup status --json | grep '"kind": "full_stuck"'
        """], capture_output=True, text=True, stdin=subprocess.DEVNULL, timeout=60)
        self.assertEqual(done.returncode, 0, done)

    @unittest.skipUnless(BOX, "needs bubblewrap, for a small drive and a read-only one")
    def test_a_file_comes_back_from_a_read_only_drive(self):
        def run(bind, *args):
            return subprocess.run(BOX + ["--ro-bind", HERE, "/tool", "--ro-bind", RESTIC, "/restic", "--bind", self.home, "/home/u",
                                         bind, self.drive, "/drive", "--clearenv", "--setenv", "HOME", "/home/u", "--setenv", "PATH", "/usr/bin",
                                         "--setenv", "NIZHO_RESTIC", "/restic", "/tool/nizho-backup"] + list(args),
                                  capture_output=True, text=True, stdin=subprocess.DEVNULL, timeout=60)
        for args in (["setup", "--to", "/drive/b"], ["now"]):
            done = run("--bind", *args)
            self.assertEqual(done.returncode, 0, done)
        for args in (["snapshots", "--json"], ["ls", "Documents"], ["restore", "Documents/report.txt", "--to", "/home/u/back"]):
            began = time.monotonic()
            done = run("--ro-bind", *args)
            self.assertEqual(done.returncode, 0, done)
            self.assertLess(time.monotonic() - began, 20, "restic itself would try for 15 minutes to write its lock")
        with open(os.path.join(self.home, "back", "Documents", "report.txt")) as f:
            self.assertEqual(f.read(), "quarterly numbers\n")

    def podman_storage(self):
        """Rootless Podman's folder: an image layer, the layer of a container with an installed program, their records,
        and what exists only here: volumes, secrets and networks."""
        storage = os.path.join(self.home, ".local", "share", "containers", "storage")
        lost = ["overlay/image/diff/usr/bin/bash", "overlay/box/diff/usr/bin/gcc", "overlay/l/ABC", "overlay-layers/layers.json",
                "overlay-images/images.json", "overlay-containers/containers.json", "overlay-containers/box/userdata/config.json",
                "db.sql", "db.sql-wal"]
        kept = ["volumes/notes/_data/diary.txt", "volumes/notes/_data/overlay/db.sql", "secrets/filedriver/secretsdata.json",
                "networks/mine.json"]
        for name in lost + kept:
            path = os.path.join(storage, name)
            os.makedirs(os.path.dirname(path), exist_ok=True)
            with open(path, "w") as f:
                f.write(f"text of {name}\n")
        return storage, lost, kept

    def test_podman_layers_are_left_out_and_volumes_secrets_and_networks_come_back(self):
        storage, lost, kept = self.podman_storage()
        # Layers hold files that not even their owner may read, such as /etc/shadow. Each was told as "not saved" every day.
        os.chmod(os.path.join(storage, lost[0]), 0)
        work = os.path.join(storage, "overlay", "box", "work", "work")
        os.makedirs(work, mode=0)
        mine = ["Projects/overlay/main.c", "Projects/db.sql", ".local/state/nizho-dev/state.json",
                ".config/containers/systemd/web.container"]
        for name in mine:
            os.makedirs(os.path.join(self.home, os.path.dirname(name)), exist_ok=True)
            with open(os.path.join(self.home, name), "w") as f:
                f.write(f"text of {name}\n")
        self.run_cli("setup", "--to", self.repo)
        code, _, err = self.run_cli("now")
        os.chmod(work, 0o700)  # or it could not be deleted after the test
        self.assertEqual((code, err), (0, ""), "nothing is told as not saved")
        self.assertNotIn("unsaved", json.loads(self.run_cli("status", "--json")[1]))
        back = os.path.join(self.tmp, "back")
        self.assertEqual(self.run_cli("restore", ".local/share/containers", "--to", back)[0], 0)
        found = {}
        for folder, _, files in os.walk(back):
            for name in files:
                path = os.path.join(folder, name)
                with open(path) as f:
                    found[os.path.relpath(path, back)] = f.read()
        self.assertEqual(found, {f".local/share/containers/storage/{name}": f"text of {name}\n" for name in kept})
        saved = subprocess.run([RESTIC, "-r", self.repo, "--password-file", nb.key_path(), "ls", "latest"],
                               capture_output=True, text=True).stdout.splitlines()
        for name in mine:
            self.assertIn(os.path.join(self.home, name), saved)

    def test_a_volume_that_cannot_be_read_is_told(self):
        """The files of a database belong to a user inside its container. That they are not saved must not go unsaid."""
        if os.geteuid() == 0:
            self.skipTest("root can read everything")
        storage, _, _ = self.podman_storage()
        data = os.path.join(storage, "volumes", "nizho-db-postgres", "_data", "18", "docker")
        os.makedirs(data, mode=0)
        self.run_cli("setup", "--to", self.repo)
        err = self.run_cli("now")[2]
        os.chmod(data, 0o700)
        self.assertIn("some files could not be read", err)
        unsaved = json.loads(self.run_cli("status", "--json")[1])["unsaved"]
        self.assertEqual([path for path, _ in unsaved["items"]], [os.path.relpath(data, self.home)])

    def test_the_backup_does_not_contain_its_own_recovery_key(self):
        self.run_cli("setup", "--to", self.repo)
        self.run_cli("now")
        ls = subprocess.run([RESTIC, "-r", self.repo, "--password-file", nb.key_path(), "ls", "latest"],
                            capture_output=True, text=True).stdout
        self.assertNotIn("backup.key", ls, "a key stored only inside the backup would be useless after a loss")
        self.assertIn("report.txt", ls)
        code, out, _ = self.run_cli("ls", ".config/nizho", "--json")
        self.assertNotIn("backup.key", out)

    def test_second_setup_and_reused_folder_are_refused(self):
        self.run_cli("setup", "--to", self.repo)
        code, _, err = self.run_cli("setup", "--to", self.repo)
        self.assertEqual(code, 1)
        self.assertIn("already set up", err)

    def test_tidy_keeps_the_newest(self):
        self.run_cli("setup", "--to", self.repo)
        self.run_cli("now")
        self.run_cli("now")
        code, out, err = self.run_cli("tidy")
        self.assertEqual(code, 0, err)
        _, out, _ = self.run_cli("list")
        self.assertGreaterEqual(len(out.strip().splitlines()), 1)

    def test_a_drive_that_went_away_between_two_files_is_not_a_finished_backup(self):
        """restic then makes the missing folders in the empty place of the drive, when it may write there, and ends with 0."""
        self.run_cli("setup", "--to", self.repo)
        self.on_this_drive(f"""[ "$1" = backup ] && {{ "{RESTIC}" "$@"; code=$?; mv "{self.repo}/config" "{self.tmp}/config"; exit $code; }}""")
        code, out, _ = self.run_cli("now")
        self.assertEqual((code, "Backup finished" in out), (1, False))
        said = json.loads(self.run_cli("status", "--json")[1])
        self.assertEqual((said["last_ok"], said["problem"]["kind"]), (None, "missing"))
        self.assertEqual(self.run_cli("now", "--quiet")[0], 0)
        self.assertIsNone(json.loads(self.run_cli("status", "--json")[1])["last_ok"])


    def test_a_part_of_the_backup_that_is_gone_is_told_and_can_be_mended(self):
        with open(os.path.join(self.home, "photo.jpg"), "wb") as f:
            f.write(os.urandom(3000000))
        told = os.path.join(self.tmp, "told")
        os.environ["NIZHO_GDBUS"] = os.path.join(self.tmp, "gdbus")
        with open(os.environ["NIZHO_GDBUS"], "w") as f:
            f.write(f'#!/bin/sh\necho "$@" >> "{told}"\n')
        os.chmod(f.name, 0o755)
        self.run_cli("setup", "--to", self.repo)

        def daily():
            return self.run_cli("now", "--quiet", "--scheduled")[0], self.run_cli("tidy", "--scheduled")[0]

        def problem():
            return (json.loads(self.run_cli("status", "--json")[1]).get("problem") or {}).get("kind")
        self.assertEqual((daily(), problem()), ((0, 0), None))
        packs = [os.path.join(r, n) for r, _, names in os.walk(os.path.join(self.repo, "data")) for n in names]
        os.unlink(max(packs, key=os.path.getsize))
        self.assertEqual(nb.load_config().get("looked"), dt.date.today().isoformat(), "the next look is in a week")
        self.assertIn("Do not delete anything on the drive", self.run_cli("restore", "photo.jpg", "--to", os.path.join(self.tmp, "no"))[2])
        cfg = nb.load_config()
        cfg["looked"] = "2026-01-01"
        nb.save_config(cfg)
        self.assertEqual((daily(), problem()), ((0, 1), "damaged"))
        said = json.loads(self.run_cli("status", "--json")[1])
        self.assertIn("Last backup: just now.", said["text"])
        self.assertNotIn("failed", said["text"])
        self.assertIn("does not exist", said["problem"]["detail"])
        self.assertEqual((daily(), problem()), ((0, 1), "damaged"), "a new backup does not take it back")
        with open(told) as f:
            self.assertEqual(len(f.read().splitlines()), 1)
        # As docs/BACKUP.md says: what is still on this computer is then saved again.
        env = dict(os.environ, RESTIC_REPOSITORY=self.repo, RESTIC_PASSWORD_FILE=nb.key_path())
        for mend in (["repair", "index"], ["repair", "snapshots", "--forget"]):  # the second: what only old copies had is lost
            subprocess.run([RESTIC] + mend, env=env, capture_output=True, check=True)
            self.assertEqual(self.run_cli("now")[0], 0)
        self.assertEqual((problem(), daily()), (None, (0, 0)))
        code, _, err = self.run_cli("restore", "photo.jpg", "--to", os.path.join(self.tmp, "back"))
        self.assertEqual(code, 0, err)
        with open(os.path.join(self.tmp, "back", "photo.jpg"), "rb") as a, open(os.path.join(self.home, "photo.jpg"), "rb") as b:
            self.assertEqual(a.read(), b.read())

    def test_a_damaged_file_with_an_odd_name_does_not_hold_back_the_others(self):
        for name in ("line\nbreak.jpg".encode(), b"caf\xe9.jpg", "\u0ba4\u0bae\u0bbf\u0bb4\u0bcd: 1.jpg".encode()):
            top = os.path.join(self.tmp, "again")
            self.home, self.repo = os.path.join(top, "home"), os.path.join(top, "drive")
            os.environ.update(HOME=self.home, XDG_CONFIG_HOME=os.path.join(self.home, ".config"))
            photos = os.path.join(self.home, "Photos")
            os.makedirs(photos)
            with open(os.path.join(photos, "good.jpg"), "w") as f:
                f.write("good")
            self.run_cli("setup", "--to", self.repo)
            self.assertEqual(self.run_cli("now")[0], 0)

            def packs():
                return {os.path.join(r, n) for r, _, names in os.walk(os.path.join(self.repo, "data")) for n in names}
            old = packs()
            with open(os.path.join(os.fsencode(photos), name), "wb") as f:
                f.write(os.urandom(3000000))
            self.assertEqual(self.run_cli("now")[0], 0)
            hurt = max(packs() - old, key=os.path.getsize)
            os.chmod(hurt, 0o600)
            with open(hurt, "r+b") as f:
                f.seek(1000000)
                f.write(b"XXXX")
            code, _, err = self.run_cli("restore", "Photos", "--to", os.path.join(top, "back"))
            self.assertEqual((code, "1 file or folder is missing: Photos/" in err), (1, True), (name, err))
            self.assertEqual(os.listdir(os.path.join(top, "back", "Photos")), ["good.jpg"], "the broken one is not there")
            shutil.rmtree(top)

    def test_a_name_that_is_not_utf_8_can_be_chosen_from_the_list(self):
        folder = os.path.join(os.fsencode(self.home), b"alte Br\xfccke")
        os.makedirs(folder)
        for name, text in ((b"caf\xe9.txt", "coffee"), (b"cafe.txt", "other"), (b"caf-\xe9\xe8.txt", "third")):
            with open(os.path.join(folder, name), "w") as f:
                f.write(text)
        self.run_cli("setup", "--to", self.repo)
        self.assertEqual(self.run_cli("now")[0], 0)
        top = next(e["name"] for e in json.loads(self.run_cli("ls", "--json")[1]) if e["name"].startswith("alte"))
        code, out, err = self.run_cli("ls", "--json", "--", top)
        self.assertEqual(code, 0, err)
        name = next(e["name"] for e in json.loads(out) if e["name"].startswith("caf\ufffd"))
        target = os.path.join(self.tmp, "back")
        done = subprocess.run([os.path.join(HERE, "nizho-backup"), "restore", "--to", target, "--", f"{top}/{name}"], capture_output=True)
        self.assertEqual(done.returncode, 0, done)
        got = os.path.join(os.fsencode(target), b"alte Br\xfccke")
        self.assertEqual(os.listdir(got), [b"caf\xe9.txt"])
        with open(os.path.join(got, b"caf\xe9.txt")) as f:
            self.assertEqual(f.read(), "coffee")

    def test_a_restore_that_was_cut_off_can_be_done_again_in_the_same_folder(self):
        self.run_cli("setup", "--to", self.repo)
        self.run_cli("now")
        target = os.path.join(self.tmp, "back")
        os.makedirs(target)
        self.on_this_drive(f"""[ "$1" = restore ] && {{ "{RESTIC}" "$@"; chmod 500 "{target}"/.nizho-restore-*; kill -KILL $PPID; exit 1; }}""")
        cut = subprocess.run([os.path.join(HERE, "nizho-backup"), "restore", "Documents", "--to", target], capture_output=True)
        self.assertEqual((cut.returncode, len(os.listdir(target))), (-signal.SIGKILL, 1))
        os.environ["NIZHO_RESTIC"] = RESTIC
        synced = []
        with mock.patch.object(os, "sync", lambda: synced.append(os.listdir(target))):
            code, _, err = self.run_cli("restore", "Documents", "--to", target)
        self.assertEqual((code, os.listdir(target)), (0, ["Documents"]), err)
        self.assertIn("Documents", synced[0], "on the disk before it is called restored")
        os.makedirs(os.path.join(target, ".nizho-restore-mine"))
        self.assertIn("not empty", self.run_cli("restore", "Documents", "--to", target)[2])
        self.assertEqual(sorted(os.listdir(target)), [".nizho-restore-mine", "Documents"])

    def test_a_file_that_appears_in_the_folder_meanwhile_is_not_replaced(self):
        self.run_cli("setup", "--to", self.repo)
        self.run_cli("now")
        target = os.path.join(self.tmp, "back")
        self.on_this_drive(f"""[ "$1" = restore ] && {{ mkdir -p "{target}/Documents"; echo newer >"{target}/Documents/report.txt"; }}""")
        code, _, err = self.run_cli("restore", "Documents/report.txt", "--to", target)
        with open(os.path.join(target, "Documents", "report.txt")) as f:
            self.assertEqual(f.read(), "newer\n")
        self.assertEqual((code, "nothing was restored" in err, os.listdir(target)), (1, True, ["Documents"]), err)

    def test_a_file_with_large_empty_parts_does_not_fill_the_disk(self):
        """The disk of a virtual machine: 200 MB long, with 2 MB in it."""
        disk = os.path.join(self.home, "disk.img")
        with open(disk, "wb") as f:
            f.write(b"\1" * 1000000)
            f.seek(150000000)
            f.write(os.urandom(1000000))
            f.truncate(200000000)
        self.run_cli("setup", "--to", self.repo)
        self.run_cli("now")
        self.assertEqual(self.run_cli("restore", "disk.img", "--to", os.path.join(self.tmp, "back"))[0], 0)
        back = os.path.join(self.tmp, "back", "disk.img")
        self.assertEqual(subprocess.run(["cmp", disk, back]).returncode, 0)
        self.assertLess(os.stat(back).st_blocks * 512, 30000000)

    def test_a_backup_inside_the_home_folder_does_not_hold_itself(self):
        repo = os.path.join(self.home, "my [backups]", "b")
        self.run_cli("setup", "--to", repo, "--allow-home")
        for _ in range(2):
            self.assertEqual(self.run_cli("now")[0], 0)
        self.assertEqual(json.loads(self.run_cli("ls", "--json", "my [backups]")[1]), [])

    def test_getting_a_file_back_without_the_key_says_what_to_do(self):
        self.run_cli("setup", "--to", self.repo)
        self.run_cli("now")
        with open(nb.key_path(), "w") as f:
            f.write("another\n")
        code, _, err = self.run_cli("snapshots", "--json")
        self.assertEqual((code, "The recovery key on this computer does not open this backup." in err, "restic" in err), (1, True, False), err)
        os.unlink(nb.key_path())
        code, _, err = self.run_cli("restore", "Documents", "--to", os.path.join(self.tmp, "back"))
        self.assertEqual((code, err), (1, "nizho-backup: The recovery key is no longer on this computer. Save your copy of the key as "
                                          ".config/nizho/backup.key in your home folder, then try again.\n"))

    def test_settings_copied_into_an_account_with_another_name_save_that_account(self):
        self.run_cli("setup", "--to", self.repo)
        self.assertEqual(self.run_cli("now")[0], 0)
        new = os.path.join(self.tmp, "another name")
        os.rename(self.home, new)
        os.environ.update(HOME=new, XDG_CONFIG_HOME=os.path.join(new, ".config"))
        with open(os.path.join(new, "later.txt"), "w") as f:
            f.write("later")
        code, _, err = self.run_cli("now")
        self.assertEqual(code, 0, err)
        self.assertIn("later.txt", self.run_cli("ls")[1])

    def test_a_drive_that_was_given_another_name_is_still_the_backup_drive(self):
        def at(place, uuid="AB12"):
            with open(os.path.join(self.tmp, "findmnt"), "w") as f:
                f.write(f"""#!/bin/sh\necho '{{"filesystems": [{{"source": "/dev/sdz1", "target": "{place}", "fstype": "exfat", "uuid": "{uuid}"}}]}}'\n""")
            os.chmod(f.name, 0o755)
        os.environ["PATH"] = self.tmp + os.pathsep + os.environ["PATH"]
        at(self.drive)
        self.run_cli("setup", "--to", self.repo)
        self.assertEqual(self.run_cli("now")[0], 0)
        first = nb.load_config()["last_ok"]
        new = os.path.join(self.tmp, "PHOTOS")
        os.rename(self.drive, new)
        at(new, "CD34")
        self.assertFalse(json.loads(self.run_cli("status", "--json")[1])["connected"], "another drive with a folder of that name")
        at(new)
        with open(nb.key_path()) as f:
            key = f.read()
        with open(nb.key_path(), "w") as f:
            f.write("another\n")
        self.assertFalse(json.loads(self.run_cli("status", "--json")[1])["connected"], "our key does not open it")
        with open(nb.key_path(), "w") as f:
            f.write(key)
        time.sleep(1.1)
        self.assertEqual(self.run_cli("now", "--quiet", "--scheduled")[0], 0)
        said = json.loads(self.run_cli("status", "--json")[1])
        self.assertEqual((said["connected"], said["repo"]), (True, os.path.join(new, "nizho-backup")))
        self.assertGreater(said["last_ok"], first)

    def test_a_drive_that_goes_away_while_files_come_back_is_not_an_empty_or_damaged_one(self):
        self.run_cli("setup", "--to", self.repo)
        self.run_cli("now")
        for when, args in (("snapshots", ["snapshots", "--json"]), ("snapshots", ["ls"]), ("restore", ["restore", "Documents", "--to", os.path.join(self.tmp, "back")])):
            self.on_this_drive(f"""[ "$1" = {when} ] && {{ mv "{self.drive}" "{self.drive}.away"; [ {when} = snapshots ] && {{ echo '[]'; exit 0; }}; }}""")
            code, out, err = self.run_cli(*args)
            os.rename(self.drive + ".away", self.drive)
            self.assertEqual((code, out, err), (1, "", "nizho-backup: The backup drive went away before this was finished. Connect it, then try again.\n"), args)
        self.assertEqual(os.listdir(os.path.join(self.tmp, "back")), [])

    def test_files_saved_again_after_a_repair_are_not_called_left_out(self):
        if "0.16" in subprocess.run([RESTIC, "version"], capture_output=True, text=True).stdout:
            self.skipTest("restic 0.16 does not say why")
        for name in ("one.bin", "two.bin"):
            with open(os.path.join(self.home, "Documents", name), "wb") as f:
                f.write(os.urandom(6 << 20))
        self.run_cli("setup", "--to", self.repo)
        self.run_cli("now")
        for folder, _, files in os.walk(os.path.join(self.repo, "data")):
            for name in files:
                if os.path.getsize(os.path.join(folder, name)) > 1 << 20:  # contents of files, not the lists of names
                    os.unlink(os.path.join(folder, name))
        env = dict(os.environ, RESTIC_REPOSITORY=self.repo, RESTIC_PASSWORD_FILE=nb.key_path())
        subprocess.run([RESTIC, "repair", "index"], env=env, check=True, capture_output=True)
        self.assertEqual(self.run_cli("now"), (0, "Backup finished.\n", ""))
        state = json.loads(self.run_cli("status", "--json")[1])
        self.assertIsNone(state.get("unsaved"), state)
        back = os.path.join(self.tmp, "back")
        self.assertEqual(self.run_cli("restore", "Documents", "--to", back)[0], 0)
        for name in ("one.bin", "two.bin"):
            with open(os.path.join(self.home, "Documents", name), "rb") as a, open(os.path.join(back, "Documents", name), "rb") as b:
                self.assertEqual(a.read(), b.read(), name)
        # A file that cannot be read is still named beside them.
        again = {"message_type": "error", "during": "archival", "item": self.home + "/a", "error": {"message": "parts of /a not found in the repository index; storing the file again"}}
        lost = dict(again, item=self.home + "/b", error={"message": "open /b: permission denied"})
        self.assertEqual(nb.not_saved(json.dumps(again) + "\n" + json.dumps(lost), self.home), {"count": 1, "items": [["b", "permission denied"]]})

    def test_what_a_backup_that_was_cut_off_left_on_the_drive_goes(self):
        def size():
            # restic 0.16 can also leave one half-written file, "-tmp-", that no command of restic removes.
            return sum(os.path.getsize(os.path.join(r, n)) for r, _, names in os.walk(self.repo) for n in names if "-tmp-" not in n) >> 20
        for i in range(12):
            with open(os.path.join(self.home, "Documents", f"{i}.bin"), "wb") as f:
                f.write(os.urandom(10 << 20))
        self.run_cli("setup", "--to", self.repo)
        # Like an eject: the run ends when some of it is on the drive.
        run = subprocess.Popen([sys.executable, os.path.join(os.path.dirname(os.path.abspath(__file__)), "nizho-backup"), "now", "--quiet", "--scheduled"], start_new_session=True)
        for _ in range(400):
            if size() > 30 or run.poll() is not None:
                break
            time.sleep(0.01)
        os.killpg(run.pid, signal.SIGTERM)
        run.wait()
        time.sleep(0.5)  # restic has a moment of its own to end
        left = size()
        self.assertGreater(left, 14)
        self.assertEqual(self.run_cli("now", "--quiet", "--scheduled")[0], 0)
        self.assertEqual(self.run_cli("tidy", "--scheduled")[0], 0)
        self.assertLess(size(), 130, f"{left} MB of the first try")
        record = os.path.join(os.environ["XDG_CONFIG_HOME"], "nizho", "backup.problem")
        self.assertFalse(os.path.exists(record), "nothing is left to do")

    def letter(self, text, when, zone="Asia/Kolkata"):
        """The daily run at WHEN, by the clock of a computer in ZONE, after TEXT was written."""
        with open(os.path.join(self.home, "letter.txt"), "w") as f:
            f.write(text)
        self.on_this_drive(f"""[ "$1" = backup ] && exec "{RESTIC}" "$@" --time "{when}" """)
        with mock.patch.dict(os.environ, TZ=zone):
            self.assertEqual(self.run_cli("now", "--quiet", "--scheduled")[0], 0, when)
            code, out, err = self.run_cli("tidy", "--scheduled")
            self.assertEqual(code, 0, err)
            return out

    def newest_letter(self):
        target = tempfile.mkdtemp(dir=self.tmp)
        code, _, err = self.run_cli("restore", "letter.txt", "--to", target)
        self.assertEqual(code, 0, err)
        with open(os.path.join(target, "letter.txt")) as f:
            return f.read()

    def test_the_newest_copy_is_the_one_made_last_in_every_time_zone(self):
        self.run_cli("setup", "--to", self.repo)
        self.letter("before the flight", "2026-12-20 23:00:00")
        self.letter("after the flight", "2026-12-20 14:00:00", "America/New_York")  # an hour and a half later
        cfg = nb.load_config()
        cfg.pop("last_id", None)  # as an older version left it: by the time alone
        nb.save_config(cfg)
        self.assertEqual(self.newest_letter(), "after the flight")
        self.assertEqual([x["time"][11:13] for x in json.loads(self.run_cli("snapshots", "--json")[1])], ["14", "23"])

    def test_a_wrong_clock_does_not_make_an_old_copy_the_newest_or_remove_the_newest(self):
        self.run_cli("setup", "--to", self.repo)
        # As many copies as the rule keeps, so that one with an earlier time has no place any more.
        for day in [f"{month:02}-01" for month in range(7, 12)] + [f"12-0{day}" for day in range(1, 8)]:
            self.letter(day, f"2026-{day} 09:00:00")
        for day in (1, 2):  # an empty clock battery
            said = self.letter(f"clock back {day}", f"2020-01-0{day} 09:00:00")
            self.assertEqual(self.newest_letter(), f"clock back {day}")
        self.assertIn("No backup was removed", said)
        self.letter("clock ahead", "2031-01-01 09:00:00")
        self.letter("day 8", "2026-12-08 09:00:00")
        self.assertEqual(self.newest_letter(), "day 8")
        times = [x["time"][:10] for x in json.loads(self.run_cli("snapshots", "--json")[1])]
        self.assertEqual(times[:3], ["2026-12-08", "2031-01-01", "2026-12-07"])
        self.assertNotIn("2020-01-01", times, "the usual tidying goes on")


@unittest.skipUnless(RESTIC, "needs a real restic (set NIZHO_RESTIC)")
class Browse(Env):
    def setUp(self):
        super().setUp()
        os.environ["NIZHO_RESTIC"] = RESTIC
        self.repo = os.path.join(self.drive, "nizho-backup")
        self.put("Documents/report.odt", "r")
        self.put("Documents/Zeta.txt", "zz")
        self.put("Documents/alpha.txt", "a")
        self.put("Documents/Old/2019/tax.pdf", "t")
        self.put("Documents/Ärger notes.txt", "u")
        self.put("Documents/my file (1).txt", "s")
        self.put("zebra.txt", "z")
        os.makedirs(os.path.join(self.home, "Documents", "Empty"))
        self.assertEqual(self.run_cli("setup", "--to", self.repo)[0], 0)
        self.assertEqual(self.run_cli("now")[0], 0)

    def put(self, rel, text):
        p = os.path.join(self.home, rel)
        os.makedirs(os.path.dirname(p), exist_ok=True)
        with open(p, "w") as f:
            f.write(text)

    def ls(self, *args):
        code, out, err = self.run_cli("ls", "--json", *args)
        self.assertEqual(code, 0, err)
        return json.loads(out)

    def names(self, *args):
        return [e["name"] for e in self.ls(*args)]

    def test_lists_the_home_folder_and_a_folder(self):
        top = self.names()
        self.assertIn("Documents", top)
        self.assertIn("zebra.txt", top)
        self.assertNotIn("report.odt", top, "only direct entries, not nested ones")
        self.assertEqual(self.names("."), top)
        self.assertEqual(self.names("Documents/"), self.names("Documents"))

    def test_nested_folder(self):
        self.assertEqual(self.names("Documents/Old"), ["2019"])
        self.assertEqual(self.names("Documents/Old/2019"), ["tax.pdf"])

    def test_sort_is_folders_first_then_names_ignoring_case(self):
        self.assertEqual(self.names("Documents"),
                         ["Empty", "Old", "alpha.txt", "my file (1).txt", "report.odt", "Zeta.txt", "Ärger notes.txt"])

    def test_unicode_and_spaces(self):
        by = {e["name"]: e for e in self.ls("Documents")}
        self.assertIn("Ärger notes.txt", by)
        self.assertEqual(self.names("Documents").count("my file (1).txt"), 1)
        code, out, _ = self.run_cli("ls", "Documents")
        self.assertIn("Ärger notes.txt", out)

    def test_json_shape(self):
        items = self.ls("Documents")
        for e in items:
            self.assertEqual(set(e), {"name", "type", "size", "mtime"})
            self.assertIn(e["type"], ("file", "dir"))
            self.assertIsInstance(e["size"], int)
        by = {e["name"]: e for e in items}
        self.assertEqual(by["Zeta.txt"]["size"], 2)
        self.assertEqual(by["Old"]["type"], "dir")
        self.assertRegex(by["Zeta.txt"]["mtime"], r"^\d{4}-\d\d-\d\dT")

    def test_plain_output_marks_folders(self):
        code, out, _ = self.run_cli("ls", "Documents")
        self.assertEqual(code, 0)
        lines = out.splitlines()
        self.assertTrue(lines[0].startswith("dir") and lines[0].endswith("Empty/"))
        self.assertTrue(lines[2].startswith("file") and lines[2].endswith("alpha.txt"))

    def test_file_deleted_since_the_backup_is_still_listed(self):
        os.remove(os.path.join(self.home, "Documents", "report.odt"))
        self.assertIn("report.odt", self.names("Documents"))

    def test_empty_folder(self):
        self.assertEqual(self.ls("Documents/Empty"), [])
        code, out, _ = self.run_cli("ls", "Documents/Empty")
        self.assertEqual((code, out.strip()), (0, "This folder is empty."))

    def test_a_file_path_is_refused_plainly(self):
        code, _, err = self.run_cli("ls", "Documents/report.odt")
        self.assertEqual(code, 1)
        self.assertIn("is a file, not a folder", err)

    def test_missing_path(self):
        code, _, err = self.run_cli("ls", "Nothing/here")
        self.assertEqual(code, 1)
        self.assertIn("not found in that backup", err)

    def test_dotdot_and_absolute_paths_are_refused(self):
        for bad in ("..", "../x", "Documents/../..", "/etc", self.home):
            code, _, err = self.run_cli("ls", bad)
            self.assertEqual(code, 1, bad)
            self.assertIn("relative to your home folder", err)

    def test_an_option_looking_name_is_not_an_option(self):
        self.put("-rf/inside.txt", "x")
        self.run_cli("now")
        code, out, err = self.run_cli("ls", "--json", "--", "-rf")
        self.assertEqual(code, 0, err)
        self.assertEqual([e["name"] for e in json.loads(out)], ["inside.txt"])

    def test_two_snapshots_show_what_changed(self):
        _, out, _ = self.run_cli("snapshots", "--json")
        first = json.loads(out)
        self.assertEqual(len(first), 1)
        os.remove(os.path.join(self.home, "Documents", "alpha.txt"))
        self.put("Documents/new.txt", "n")
        self.assertEqual(self.run_cli("now")[0], 0)
        _, out, _ = self.run_cli("snapshots", "--json")
        snaps = json.loads(out)
        self.assertEqual(len(snaps), 2)
        self.assertGreater(snaps[0]["time"], snaps[1]["time"], "newest first")
        self.assertEqual(snaps[1]["id"], first[0]["id"])
        old = self.names("Documents", "--snapshot", snaps[1]["id"])
        new = self.names("Documents")
        self.assertIn("alpha.txt", old)
        self.assertNotIn("new.txt", old)
        self.assertNotIn("alpha.txt", new)
        self.assertIn("new.txt", new)
        self.assertEqual(self.names("Documents", "--snapshot", snaps[1]["id"][:8]), old)
        code, _, err = self.run_cli("ls", "--snapshot", "deadbeef")
        self.assertEqual(code, 1)
        self.assertIn("was not found", err)

    def test_home_reached_through_a_symlink(self):
        link = os.path.join(self.tmp, "homelink")
        os.symlink(self.home, link)
        os.environ["HOME"] = link
        self.assertIn("Documents", self.names())
        self.assertIn("alpha.txt", self.names("Documents"))

    def test_no_backups_yet_and_drive_missing(self):
        other = os.path.join(self.tmp, "second")
        nb.save_config({"repo": other, "paths": [self.home]})
        os.makedirs(other)
        env = dict(os.environ, RESTIC_REPOSITORY=other, RESTIC_PASSWORD_FILE=nb.key_path())
        subprocess.run([RESTIC, "init", "-q"], env=env, check=True, capture_output=True)
        code, out, _ = self.run_cli("ls")
        self.assertEqual((code, out.strip()), (0, "There are no backups yet."))
        code, out, _ = self.run_cli("ls", "--json")
        self.assertEqual((code, json.loads(out)), (0, []))
        shutil.rmtree(other)
        for cmd in (["ls"], ["snapshots", "--json"]):
            code, _, err = self.run_cli(*cmd)
            self.assertEqual(code, 1)
            self.assertIn("drive is not connected", err)

    def test_ls_before_setup(self):
        os.remove(nb.config_path())
        code, _, err = self.run_cli("ls")
        self.assertEqual(code, 1)
        self.assertIn("not set up", err)


if __name__ == "__main__":
    unittest.main()
