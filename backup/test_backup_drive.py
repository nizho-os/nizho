"""The daily backup opens its own drive when that is plugged in and closed, and closes it again.

    cd backup && python3 -m unittest test_backup_drive

Runs the lines of nizho-backup.service with the real restic, on a bus of its own with stand-ins for UDisks2, logind and the
screen lock. "Open" and "closed" are two places of one folder. The real buses and drives are never asked.
"""
import json
import os
import shlex
import shutil
import subprocess
import sys
import tempfile
import time
import unittest
import warnings

HERE = os.path.dirname(os.path.abspath(__file__))
TOOL = os.path.join(HERE, "nizho-backup")
UNIT = os.path.join(HERE, "..", "system", "systemd", "nizho-backup.service")
RESTIC = os.environ.get("NIZHO_RESTIC") or shutil.which("restic")
U = "org.freedesktop.UDisks2"


def stand_in(folder):
    """The process with the three services. What it says stands in state.json, what it was asked in calls."""
    from gi.repository import Gio, GLib
    warnings.simplefilter("ignore")  # register_object has another name in the newest PyGObject
    faces = Gio.DBusNodeInfo.new_for_xml(f"""<node>
    <interface name="org.freedesktop.DBus.ObjectManager"><method name="GetManagedObjects"><arg type="a{{oa{{sa{{sv}}}}}}" direction="out"/></method></interface>
    <interface name="{U}.Filesystem"><method name="Mount"><arg type="a{{sv}}" direction="in"/><arg type="s" direction="out"/></method>
      <method name="Unmount"><arg type="a{{sv}}" direction="in"/></method></interface>
    <interface name="org.freedesktop.login1.Manager"><method name="GetUser"><arg type="u" direction="in"/><arg type="o" direction="out"/></method></interface>
    <interface name="org.freedesktop.DBus.Properties"><method name="Get"><arg type="s" direction="in"/><arg type="s" direction="in"/><arg type="v" direction="out"/></method>
      <method name="GetAll"><arg type="s" direction="in"/><arg type="a{{sv}}" direction="out"/></method></interface>
    <interface name="org.freedesktop.ScreenSaver"><method name="GetActive"><arg type="b" direction="out"/></method></interface></node>""")
    V = GLib.Variant

    def state():
        with open(os.path.join(folder, "state.json")) as f:
            return json.load(f)

    def keep(s):
        with open(os.path.join(folder, "state.new"), "w") as f:
            json.dump(s, f)
        os.rename(f.name, os.path.join(folder, "state.json"))

    def called(con, sender, path, face, method, args, call):
        s, name = state(), path.rsplit("/", 1)[-1]
        d = s["drives"].get(name)
        if method == "GetManagedObjects":
            things = {}
            for n, x in s["drives"].items():
                things[f"/org/freedesktop/UDisks2/block_devices/{n}"] = {
                    U + ".Block": {"IdUUID": V("s", x["uuid"]), "Drive": V("o", f"/org/freedesktop/UDisks2/drives/{n}"),
                                   "CryptoBackingDevice": V("o", x.get("crypto", "/")), "HintIgnore": V("b", False), "ReadOnly": V("b", False),
                                   "Configuration": V("a(sa{sv})", [("fstab", {})] if x.get("fstab") else [])},
                    U + ".Filesystem": {"MountPoints": V("aay", [os.fsencode(x["at"]) + b"\0"] if x["open"] else [])}}
                things[f"/org/freedesktop/UDisks2/drives/{n}"] = {U + ".Drive": {"TimeDetected": V("t", x["since"])}}
            return call.return_value(V("(a{oa{sa{sv}}})", (things,)))
        if method == "GetUser":
            return call.return_value(V("(o)", ("/org/freedesktop/login1/user/me",)))
        if method == "Get":
            return call.return_value(V("(v)", (V("(so)", ("2", "/org/freedesktop/login1/session/_32")),)))
        if method == "GetAll":
            return call.return_value(V("(a{sv})", ({"Active": V("b", s["active"]), "LockedHint": V("b", s["locked"]), "Remote": V("b", False)},)))
        if method == "GetActive" and s["saver"] is None:
            return call.return_dbus_error("org.freedesktop.DBus.Error.NoReply", "no answer")
        if method == "GetActive":
            return call.return_value(V("(b)", (s["saver"],)))
        with open(os.path.join(folder, "calls"), "a") as f:
            f.write(f"{method} {name} {args.unpack()[0].get('auth.no_user_interaction')}\n")
        failed = lambda text: call.return_dbus_error(U + ".Error.Failed", text)
        if not d:
            return failed("No such object")
        if method == "Mount":
            if d["open"]:
                return failed(f"Device /dev/{name} is already mounted at `{d['at']}'.")
            if d.get("refuse"):
                return failed("Not authorized to perform operation")
            os.rename(d["closed"], d["at"])
            d["open"] = True
            if s.get("pull") == "opened":
                os.rename(d["at"], d["closed"])
                del s["drives"][name]
            keep(s)
            return call.return_value(V("(s)", (d["at"],)))
        if not d["open"]:
            return failed("Not mounted")
        if d.get("busy"):
            d["busy"] -= 1
            keep(s)
            return failed(f"Error unmounting /dev/{name}: target is busy")
        os.rename(d["at"], d["closed"])
        d["open"] = False
        keep(s)
        call.return_value(None)

    con = Gio.bus_get_sync(Gio.BusType.SESSION)
    paths = {"/org/freedesktop/UDisks2": ["org.freedesktop.DBus.ObjectManager"], "/org/freedesktop/login1": ["org.freedesktop.login1.Manager"],
             "/org/freedesktop/login1/user/me": ["org.freedesktop.DBus.Properties"], "/org/freedesktop/login1/session/_32": ["org.freedesktop.DBus.Properties"],
             "/org/freedesktop/ScreenSaver": ["org.freedesktop.ScreenSaver"],
             **{f"/org/freedesktop/UDisks2/block_devices/{n}": [U + ".Filesystem"] for n in ("sdb1", "sdc1")}}
    for path, names in paths.items():
        for n in names:
            con.register_object(path, faces.lookup_interface(n), called, None, None)
    for n in (U, "org.freedesktop.login1", "org.freedesktop.ScreenSaver"):
        con.call_sync("org.freedesktop.DBus", "/org/freedesktop/DBus", "org.freedesktop.DBus", "RequestName", V("(su)", (n, 0)), None, 0, -1, None)
    open(os.path.join(folder, "ready"), "w").close()
    GLib.MainLoop().run()


@unittest.skipUnless(RESTIC, "restic is not installed")
class OwnDrive(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.mkdtemp(prefix="nizho-backup-drive-")
        self.addCleanup(shutil.rmtree, self.tmp, True)
        d = lambda *p: os.path.join(self.tmp, *p)
        for x in ("bin", "conf", "home/papers", "media/T7", "ps", "sys"):
            os.makedirs(d(*x.split("/")))
        # As on a real computer: the run folder is on a tmpfs, not on the disk with the settings.
        self.run_folder = tempfile.mkdtemp(prefix="nizho-backup-drive-", dir="/dev/shm")
        self.addCleanup(shutil.rmtree, self.run_folder, True)
        self.assertNotEqual(os.stat(self.run_folder).st_dev, os.stat(self.tmp).st_dev, "both on one file system: a wrong rename would not show")
        with open(d("home", "papers", "a.txt"), "w") as f:
            f.write("a letter\n")
        # findmnt knows real mounts only; this one knows the folders that stand for open drives.
        self.write("bin/findmnt", f"""#!{sys.executable} -I
import json, sys
drives = [x for x in json.load(open({d('state.json')!r}))["drives"].values() if x["open"]]
if "-T" in sys.argv:
    path = sys.argv[sys.argv.index("-T") + 1]
    drives = [x for x in drives if (path + "/").startswith(x["at"] + "/")]
print(json.dumps({{"filesystems": [{{"source": "/dev/nizho-none", "target": x["at"], "fstype": "ext4", "uuid": x["uuid"]}} for x in drives]}}))
""")
        self.write("bin/systemctl", "#!/bin/sh\necho enabled\n")
        # Runs "$1.before" of this folder just before restic does that.
        self.write("bin/restic", f"""#!/bin/sh
for a; do case $a in backup|prune|cat|forget) [ ! -x {d()}/$a.before ] || {{ mv {d()}/$a.before {d()}/$a.done; {d()}/$a.done; }}; echo $a >> {d('asked')}; break;; esac; done
exec {shlex.quote(RESTIC)} "$@"
""")
        address = "unix:path=" + d("bus")
        self.env = {"PATH": d("bin") + ":/usr/bin:/bin", "HOME": d("home"), "XDG_CONFIG_HOME": d("conf"), "XDG_RUNTIME_DIR": self.run_folder, "XDG_CACHE_HOME": d("cache"),
                    "NIZHO_RESTIC": d("bin", "restic"), "NIZHO_BACKUP_PS": d("ps"), "NIZHO_BACKUP_SYSTEMCTL": d("bin", "systemctl"), "NIZHO_GDBUS": "/bin/true",
                    "DBUS_SESSION_BUS_ADDRESS": address, "DBUS_SYSTEM_BUS_ADDRESS": address, "LANG": "C.UTF-8"}
        self.t7 = {"uuid": "AB-12", "at": d("media", "T7"), "closed": d("sys", "T7"), "open": True, "since": 1}
        self.state = {"drives": {"sdb1": self.t7}, "active": True, "locked": False, "saver": False}
        self.keep()
        self.service(["dbus-daemon", "--session", "--nofork", "--nopidfile", "--address=" + address], d("bus"))
        self.service([sys.executable, os.path.abspath(__file__), "--stand-in", self.tmp], d("ready"))
        self.repo = d("media", "T7", "nizho-backup")
        self.good("setup", "--to", self.repo)
        self.closed()

    def write(self, name, text):
        with open(os.path.join(self.tmp, name), "w") as f:
            f.write(text)
        os.chmod(f.name, 0o755)

    def service(self, line, sign):
        p = subprocess.Popen(line, env=self.env, stdin=subprocess.DEVNULL)
        self.addCleanup(p.wait)
        self.addCleanup(p.kill)
        for _ in range(200):
            if os.path.exists(sign):
                return
            time.sleep(0.05)
        self.fail(f"{line[0]} did not start")

    def keep(self):
        with open(os.path.join(self.tmp, "state.json"), "w") as f:
            json.dump(self.state, f)

    def now(self):
        with open(os.path.join(self.tmp, "state.json")) as f:
            self.state = json.load(f)
        return self.state

    def closed(self, name="sdb1", **more):
        d = self.state["drives"][name]
        if d["open"]:
            os.rename(d["at"], d["closed"])
        d.update(open=False, **more)
        self.keep()

    def tool(self, *args):
        return subprocess.run([sys.executable, "-I", TOOL, *args], env=self.env, stdin=subprocess.DEVNULL, capture_output=True, text=True, timeout=120)

    def good(self, *args):
        p = self.tool(*args)
        self.assertEqual(p.returncode, 0, p.stdout + p.stderr)
        return p.stdout

    def unit(self):
        """What systemd does with the unit: the condition, the backup, what follows, and what always comes last."""
        with open(UNIT) as f:
            lines = [x.strip().split("=", 1) for x in f if x.startswith("Exec")]
        run = lambda key: [self.tool(*shlex.split(v)[1:]) for k, v in lines if k == key]
        made = all(p.returncode == 0 for p in run("ExecCondition"))
        if made and all(p.returncode == 0 for p in run("ExecStart")):
            run("ExecStartPost")
        run("ExecStopPost")
        return made

    def calls(self):
        return self.lines("calls")

    def lines(self, name):
        try:
            with open(os.path.join(self.tmp, name)) as f:
                return f.read().splitlines()
        except FileNotFoundError:
            return []

    def saved(self):
        return json.loads(self.good("status", "--json"))["last_ok"]

    def copies(self, place):
        folder = os.path.join(place, "nizho-backup", "snapshots")
        return len(os.listdir(folder))

    def notes(self):
        return sorted(x for x in os.listdir(self.run_folder) if x.startswith("nizho-backup."))

    def nothing_was_opened(self):
        self.assertFalse(self.unit())
        self.assertEqual((self.calls(), self.lines("asked").count("backup")), ([], 0))
        self.assertIsNone(self.saved())

    def test_a_closed_drive_is_opened_saved_to_and_closed(self):
        said = json.loads(self.good("status", "--json"))
        self.assertEqual((said["connected"], said.get("closed")), (False, True))
        self.assertIn("The backup drive is not open.", said["text"])
        self.assertTrue(self.unit())
        self.assertEqual(self.calls(), ["Mount sdb1 True", "Unmount sdb1 True"], "never with a window for a password")
        self.assertEqual(self.copies(self.t7["closed"]), 1)
        self.assertTrue(self.saved())
        self.assertEqual((self.notes(), self.now()["drives"]["sdb1"]["open"]), ([], False))
        self.assertFalse(self.unit(), "once a day")
        self.assertEqual(len(self.calls()), 2)

    def test_a_drive_the_person_opened_stays_open(self):
        self.good("status")
        os.rename(self.t7["closed"], self.t7["at"])
        self.state["drives"]["sdb1"]["open"] = True
        self.keep()
        self.assertTrue(self.unit())
        self.assertEqual((self.calls(), self.copies(self.t7["at"])), ([], 1))

    def test_nothing_is_opened_behind_a_locked_screen_or_for_somebody_else(self):
        for change in ({"locked": True}, {"saver": True}, {"saver": None}, {"active": False}):
            with self.subTest(change):
                self.state.update({"locked": False, "saver": False, "active": True, **change})
                self.keep()
                self.nothing_was_opened()

    def test_drives_that_are_left_alone(self):
        for change in ({"crypto": "/org/freedesktop/UDisks2/block_devices/sdb"}, {"fstab": True}, {"uuid": "CD-34"}):
            with self.subTest(change):
                self.state["drives"]["sdb1"] = {**self.t7, "open": False, **change}
                self.keep()
                self.nothing_was_opened()
                here = "uuid" not in change
                self.assertIn("is not open." if here else "is not connected.", json.loads(self.good("status", "--json"))["text"], "the page tells what to do")

    def test_of_two_drives_with_one_number_neither_is_opened(self):
        self.state["drives"]["sdc1"] = {**self.t7, "open": False, "closed": os.path.join(self.tmp, "sys", "other")}
        self.keep()
        self.nothing_was_opened()

    def test_another_drive_is_never_touched(self):
        other = {"uuid": "EF-56", "at": os.path.join(self.tmp, "media", "OTHER"), "closed": os.path.join(self.tmp, "sys", "other"), "open": False, "since": 1}
        os.makedirs(other["closed"])
        self.state["drives"]["sdc1"] = other
        self.keep()
        self.assertTrue(self.unit())
        self.assertEqual({x.split()[1] for x in self.calls()}, {"sdb1"})

    def test_a_stick_with_a_copied_number_is_not_written_to(self):
        ours = os.path.join(self.tmp, "nizho-backup")  # our key opens this one, but it is not on the drive
        os.rename(os.path.join(self.t7["closed"], "nizho-backup"), ours)
        for kind in ("empty", "another backup", "a link to elsewhere"):
            with self.subTest(kind):
                fake = self.t7["closed"]
                shutil.rmtree(fake, True)
                os.makedirs(fake)
                if kind == "another backup":
                    subprocess.run([RESTIC, "init", "-q", "-r", os.path.join(fake, "nizho-backup")], env={**self.env, "RESTIC_PASSWORD": "other"}, check=True)
                if kind == "a link to elsewhere":
                    os.symlink(ours, os.path.join(fake, "nizho-backup"))
                self.state["drives"]["sdb1"]["since"] += 1
                self.keep()
                files = lambda: sorted((r, tuple(f), os.stat(r).st_mtime_ns) for r, _, f in os.walk(fake))
                before, seen = files(), len(self.calls())
                self.unit()
                self.assertEqual(self.calls()[seen:], ["Mount sdb1 True", "Unmount sdb1 True"])
                self.assertEqual((files(), self.lines("asked").count("backup")), (before, 0))
                self.assertFalse(self.unit(), "not again until it is plugged in again")
                self.assertEqual(len(self.calls()), seen + 2)
                self.assertIsNone(self.saved())

    def test_a_drive_that_may_not_be_opened(self):
        self.closed(refuse=True)
        self.unit()
        self.assertEqual([x for x in self.calls() if x.startswith("Mount")], ["Mount sdb1 True"])
        self.assertEqual((self.saved(), self.notes(), self.lines("asked").count("backup")), (None, [], 0))
        self.assertNotIn("problem", json.loads(self.good("status", "--json")))

    def test_pulled_out_at_each_moment(self):
        gone = f"""#!{sys.executable} -I
import json, os
s = json.load(open({self.tmp!r} + "/state.json"))
d = s["drives"].pop("sdb1")
os.rename(d["at"], d["closed"])
json.dump(s, open({self.tmp!r} + "/state.json", "w"))
"""
        for moment in ("opened", "cat", "backup", "prune"):
            with self.subTest(moment):
                self.state = {"drives": {"sdb1": {**self.t7, "open": False, "since": self.now().get("n", 1) + 1}}, "active": True, "locked": False, "saver": False,
                              "n": self.now().get("n", 1) + 1, "pull": moment}
                self.keep()
                if moment != "opened":
                    self.write(moment + ".before", gone)
                self.unit()
                self.assertEqual([x for x in self.calls() if x.startswith("Mount")], ["Mount sdb1 True"] * (self.state["n"] - 1))
                self.assertNotIn("nizho-backup.opened", self.notes())
                self.assertFalse(os.path.exists(self.t7["at"]), "nothing is written where the drive was")
                said = json.loads(self.good("status", "--json"))
                self.assertNotIn("problem", said)
                if moment != "prune":
                    self.assertIsNone(said["last_ok"])
        subprocess.run([RESTIC, "check", "-q", "--no-lock", "-r", os.path.join(self.t7["closed"], "nizho-backup"), "--password-file",
                        os.path.join(self.tmp, "conf", "nizho", "backup.key")], env=self.env, check=True)

    def test_a_drive_in_use_stays_open_and_a_short_use_is_waited_for(self):
        self.closed(busy=3)
        self.unit()
        self.assertFalse(self.now()["drives"]["sdb1"]["open"])
        self.assertEqual(len(self.calls()), 5)
        os.rename(self.t7["closed"], self.t7["at"])
        self.state["drives"]["sdb1"].update(open=True, busy=99)
        self.keep()
        with open(os.path.join(self.run_folder, "nizho-backup.opened"), "w") as f:
            json.dump({"path": "/org/freedesktop/UDisks2/block_devices/sdb1", "uuid": "AB-12", "since": 1}, f)
        self.good("close")
        self.assertTrue(self.now()["drives"]["sdb1"]["open"], "never by force")
        self.assertEqual(self.notes(), [])

    def test_only_what_was_opened_is_closed(self):
        os.rename(self.t7["closed"], self.t7["at"])
        self.state["drives"]["sdb1"].update(open=True, since=2)  # pulled out, plugged in again and opened by the person
        self.keep()
        with open(os.path.join(self.run_folder, "nizho-backup.opened"), "w") as f:
            json.dump({"path": "/org/freedesktop/UDisks2/block_devices/sdb1", "uuid": "AB-12", "since": 1}, f)
        self.good("close")
        self.assertEqual(self.calls(), [])

    def test_a_person_who_starts_to_use_it_keeps_it(self):
        self.write("backup.before", f"#!/bin/sh\nexec {sys.executable} -I {shlex.quote(TOOL)} restore /nothing --to {self.tmp}/back\n")
        self.unit()
        self.assertEqual(self.calls(), ["Mount sdb1 True"])

    def test_an_ejected_drive_waits_until_it_is_plugged_in_again(self):
        self.good("make-way")
        self.nothing_was_opened()
        self.state["drives"]["sdb1"]["since"] = 2
        self.keep()
        self.assertTrue(self.unit())
        self.assertTrue(self.saved())


if __name__ == "__main__":
    if sys.argv[1:2] == ["--stand-in"]:
        stand_in(sys.argv[2])
    else:
        unittest.main()
