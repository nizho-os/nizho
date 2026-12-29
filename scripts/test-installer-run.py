#!/usr/bin/env python3
"""Runs the real installer backend against made-up disks (files) in a closed box, with stand-ins for every tool that
would touch a disk, a mount or the firmware. sfdisk and wipefs are the real ones: they read the files.

The box has its own /run, /dev, /sys and /tmp, and in it the test is root without any right outside (bubblewrap).
Build the backend first: cargo build --manifest-path nizho-install/Cargo.toml, or name one in NIZHO_INSTALL_BIN.
"""
import json
import os
import shutil
import signal
import stat
import subprocess
import tempfile
import time
import unittest

HERE = os.path.dirname(os.path.dirname(os.path.realpath(__file__)))
TARGET = os.environ.get("CARGO_TARGET_DIR") or f"{HERE}/nizho-install/target"
BIN = os.environ.get("NIZHO_INSTALL_BIN") or f"{TARGET}/debug/nizho-install"
GIB = 1 << 30
BUSY = "An install is still running. Leave the computer on."
KEY = "-".join(["cbdefghi"] * 8)
SIZE = 48 * GIB
ESP_ID = "b9989227-f59f-4333-8fb0-d72f36d9b194"

# One program for every stand-in: it notes what it was asked in /box/ran and answers from /box. `/box/hang-NAME` makes
# it wait until that file is gone, `/box/fail-NAME` makes it fail with that file's words.
TOOL = r'''#!/usr/bin/python3 -I
import json, os, subprocess, sys, time
name, args = os.path.basename(sys.argv[0]), sys.argv[1:]
with open("/box/ran", "a") as f:
    f.write(json.dumps([name] + args) + "\n")
verb = next((a for a in args if not a.startswith("-")), "")
for n in (name, f"{name}-{verb}", f"{name}-write" if "--dry-run=no" in args else name):
    while os.path.exists(f"/box/hang-{n}"):
        time.sleep(0.02)
    if os.path.exists(f"/box/fail-{n}"):
        sys.exit(open(f"/box/fail-{n}").read())
box = json.load(open("/box/state.json"))
if name == "lsblk":
    if "-bdJ" in args:
        d = next(x for x in box["disks"] if x["path"] == args[-1])
        print(json.dumps({"blockdevices": [{"size": d["size"], "serial": d["serial"]}]}))
    elif "PATH,TYPE,SIZE" in " ".join(args):
        print(json.dumps({"blockdevices": box["disks"]}))
    elif "-J" in args:
        print('{"blockdevices": []}')
elif name == "findmnt":
    sys.exit(1)
elif name == "systemd-inhibit":
    while args[0].startswith("--"):
        args.pop(0)
    sys.exit(subprocess.call(args))
elif name == "systemd-repart":
    defs = next(a.split("=", 1)[1] for a in args if a.startswith("--definitions="))
    disk, at, rows = args[-1], 1 << 20, []
    sizes = {"00-esp.conf": 600 << 20, "10-boot.conf": 2 << 30, "20-root.conf": 40 << 30}
    ids = {"00-esp.conf": box["esp"], "10-boot.conf": "b708b126-50d4-48df-952e-3ff66ab00bfd", "20-root.conf": "fef07359-9f07-4991-b8fe-520fc3272ef1"}
    for f in sorted(os.listdir(defs)):
        label = next(l.split("=", 1)[1].strip() for l in open(f"{defs}/{f}") if l.startswith("Label="))
        rows.append({"type": "x", "label": label, "uuid": ids[f], "partno": len(rows), "file": f"{defs}/{f}", "node": f"{disk}{len(rows) + 1}",
                     "offset": at, "old_size": 0, "raw_size": sizes[f], "activity": "create"})
        at += sizes[f]
    if "--dry-run=no" in args:
        table = "label: gpt\n" + "".join(f"start={r['offset'] // 512}, size={r['raw_size'] // 512}, uuid={r['uuid']}, name=\"{r['label']}\"\n" for r in rows)
        subprocess.run(["/usr/bin/sfdisk", "--no-reread", "--no-tell-kernel", "-q", disk], input=table, text=True, check=True)
    print(json.dumps(rows))
elif name == "systemd-cryptenroll":
    slots = "/box/slots"
    if "--recovery-key" in args:
        print(box["key"])
    elif "--tpm2-device=auto" in args and "chip" not in box["lies"]:
        open(slots, "a").write("   2 tpm2\n")
    elif len(args) == 1:
        print("SLOT TYPE\n   0 password\n   1 recovery\n" + (open(slots).read() if os.path.exists(slots) else ""))
elif name == "cryptsetup":
    if "--test-passphrase" in args:
        tried = open(args[args.index("--key-file") + 1]).read()
        if tried == box["key"] and "key" in box["lies"]:
            sys.exit("No key available with this passphrase.")
    print({"luksUUID": "11111111-2222-3333-4444-555555555555"}.get(verb, "Key slot 0 unlocked."))
elif name == "mount":
    os.makedirs(f"{args[-1]}/ostree/deploy/default/deploy/abc.0", exist_ok=True)
elif name == "bootc":
    for f in ("efi/EFI/fedora/shimx64.efi", "loader/entries/ostree-1.conf"):
        if os.path.basename(f) not in box["lies"]:
            os.makedirs(os.path.dirname(f"{args[-1]}/boot/{f}"), exist_ok=True)
            open(f"{args[-1]}/boot/{f}", "w").write("x")
elif name == "efibootmgr":
    print(f"BootOrder: 0001\nBoot0001* Nizho\tHD(1,GPT,{box['esp']},0x800,0x12c000)/\\EFI\\fedora\\shimx64.efi")
'''
TOOLS = "lsblk findmnt systemd-inhibit systemd-repart systemd-cryptenroll cryptsetup mount umount efibootmgr udevadm partx blockdev blkid bootc df dmsetup".split()


class Box:
    """A computer with made-up disks. Every command runs in its own process tree but sees the same /run."""

    def __init__(self, *disks):
        self.dir = tempfile.mkdtemp(prefix="nizho-box-")
        for d in ("bin", "box", "dev", "run", "image"):
            os.mkdir(f"{self.dir}/{d}")
        # A copy of the backend: as root, bubblewrap looks for what it binds with the rights of the box only, and the
        # checkout can lie in a folder that is closed to those (the home folder of the account on the build machine).
        shutil.copy(BIN, f"{self.dir}/nizho-install")
        with open(f"{self.dir}/two", "w") as f:
            f.write("2\n")
        with open(f"{self.dir}/image.efi-vendor", "w") as f:
            f.write("/usr/lib/efi/shim/16.1-7/EFI/fedora/shimx64.efi\n")
        for t in TOOLS:
            path = f"{self.dir}/bin/{t}"
            with open(path, "w") as f:
                f.write(TOOL)
            os.chmod(path, 0o755)
        with open(f"{self.dir}/image.system-release", "w") as f:
            f.write("Nizho release 44\n")
        self.disks = []
        self.lies = []
        for name, content in disks:
            with open(f"{self.dir}/dev/{name}", "wb") as f:
                f.truncate(SIZE)
                for at, data in content:
                    f.seek(at)
                    f.write(data)
            self.disks.append({"path": f"/dev/{name}", "type": "disk", "size": SIZE, "ro": False, "rm": False, "tran": "usb", "model": "Dock",
                               "serial": None, "fstype": None, "pttype": None, "log-sec": 512})
        self.state()
        self.started = []

    def state(self):
        with open(f"{self.dir}/box/state.json", "w") as f:
            json.dump({"disks": self.disks, "key": KEY, "esp": ESP_ID, "lies": self.lies}, f)

    def file(self, name):
        return f"{self.dir}/{name}"

    def work(self):
        """Every file the installer left in its work folder, with what is in it."""
        found = {}
        for n in os.listdir(self.file("run/nizho-install")):
            path = self.file(f"run/nizho-install/{n}")
            if os.path.isfile(path):
                with open(path, errors="replace") as f:
                    found[n] = f.read()
        return found

    def set(self, name, words=""):
        with open(self.file(f"box/{name}"), "w") as f:
            f.write(words)

    def unset(self, name):
        os.unlink(self.file(f"box/{name}"))

    def ran(self, tool=""):
        try:
            with open(self.file("box/ran")) as f:
                return [c for c in map(json.loads, f) if c[0] == tool or not tool]
        except OSError:
            return []

    def start(self, *args, run=None, **kw):
        cmd = ["bwrap", "--unshare-user", "--unshare-net", "--uid", "0", "--gid", "0", "--ro-bind", "/usr", "/usr", "--symlink", "usr/bin", "/bin", "--symlink", "usr/lib", "/lib",
               "--symlink", "usr/lib64", "/lib64", "--ro-bind-try", "/etc/ld.so.cache", "/etc/ld.so.cache", "--proc", "/proc", "--dev", "/dev", "--tmpfs", "/tmp", "--dir", "/sys/firmware/efi", "--ro-bind", self.file("two"), "/sys/class/tpm/tpm0/tpm_version_major", "--ro-bind", self.file("two"), "/dev/tpmrm0",
               *(run or ["--bind", self.file("run"), "/run"]), "--bind", self.file("box"), "/box", "--ro-bind", self.file("bin"), "/bin-box", "--ro-bind", self.file("nizho-install"), "/nizho-install",
               "--ro-bind", self.dir, "/iso"]
        for d in self.disks:
            cmd += ["--bind", self.file(f"dev/{os.path.basename(d['path'])}"), d["path"]]
        cmd += ["--setenv", "PATH", "/bin-box:/usr/bin:/usr/sbin", *([] if run else ["/nizho-install"]), *args]
        p = subprocess.Popen(cmd, stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True, start_new_session=True, **kw)
        self.started.append(p)
        return p

    def tool(self, name, text):
        with open(self.file(f"bin/{name}"), "w") as f:
            f.write(text)
        os.chmod(self.file(f"bin/{name}"), 0o755)

    def call(self, *args, text="", **kw):
        out, err = self.start(*args, **kw).communicate(text, timeout=60)
        return Said(out, err, self.started[-1].returncode)

    def plan(self, disk, mode, *more):
        return self.call("plan", "--disk", disk, "--mode", mode, "--image", "oci:/iso/image", "--out", f"/run/nizho-install/{os.path.basename(disk)}.json", *more)

    def apply(self, disk, mode, secret="a long passphrase", serial=()):
        p = self.start("apply", "--plan", f"/run/nizho-install/{os.path.basename(disk)}.json", "--disk", disk, "--size", str(SIZE), *serial, "--mode", mode, "--encrypt", "yes")
        p.stdin.write(secret + "\n")
        p.stdin.close()
        p.stdin = None
        return p

    def pid(self, words):
        """The process in the box whose command line holds all of these words, not bubblewrap's own."""
        for pid in filter(str.isdigit, os.listdir("/proc")):
            try:
                with open(f"/proc/{pid}/cmdline", "rb") as f:
                    line = f.read().decode(errors="replace").split("\0")
                with open(f"/proc/{pid}/mountinfo") as f:
                    if os.path.basename(self.dir) not in f.read():
                        continue
            except OSError:
                continue
            if line[0] != "bwrap" and all(any(w in a for a in line) for w in words):
                return int(pid)
        return None

    def wait(self, test, what, seconds=20):
        end = time.monotonic() + seconds
        while time.monotonic() < end:
            r = test()
            if r:
                return r
            time.sleep(0.02)
        raise AssertionError(f"waited {seconds} s for {what}")

    def close(self):
        for n in os.listdir(self.file("box")):
            if n.startswith("hang-"):
                self.unset(n)
        for p in self.started:
            if p.poll() is None:
                os.killpg(p.pid, signal.SIGKILL)
            p.communicate() if p.stdin is None or not p.stdin.closed else p.wait()
        shutil.rmtree(self.dir, ignore_errors=True)


class Said:
    def __init__(self, out, err, code):
        self.out, self.err, self.code = out, err, code
        self.events = [json.loads(line) for line in out.splitlines() if line.startswith("{") and line.endswith("}") and '"event"' in line]

    @property
    def last(self):
        return self.events[-1] if self.events else {}

    @property
    def message(self):
        return self.last.get("message", "")


def noise(n):
    return os.urandom(n)


def setUpModule():
    """One stop with bubblewrap's own words where no box can start here, instead of a failure in every test."""
    b = Box()
    try:
        r = b.call("true", run=["--bind", b.file("run"), "/run"])
    finally:
        b.close()
    if r.code:
        raise RuntimeError(f"the box does not start here: {r.err.strip() or f'code {r.code}, no words'}")


class Test(unittest.TestCase):
    def box(self, *disks):
        b = Box(*disks)
        self.addCleanup(b.close)
        return b

    def installing(self, step="bootc"):
        """An install on /dev/a that stands still while it copies; /dev/b is empty and planned."""
        b = self.box(("a", []), ("b", []))
        for d in ("/dev/a", "/dev/b"):
            self.assertEqual(b.plan(d, "empty").code, 0)
        b.set(f"hang-{step}")
        p = b.apply("/dev/a", "empty")
        b.wait(lambda: b.ran(step), f"{step} to start")
        return b, p

    def untouched(self, b, name):
        with open(b.file(f"dev/{name}"), "rb") as f:
            self.assertEqual(f.read(1 << 20), bytes(1 << 20), f"/dev/{name} was written")


class OneInstall(Test):
    def test_a_second_install_is_refused_while_one_runs(self):
        b, p = self.installing()
        for args in (["plan", "--disk", "/dev/b", "--mode", "empty", "--image", "oci:/iso/image"], ["probe"], ["check"], ["seen"]):
            r = b.call(*args)
            self.assertEqual((r.code, r.message), (3, BUSY), args[0])
        two = b.apply("/dev/b", "empty")
        out, err = two.communicate(timeout=20)
        self.assertEqual((two.returncode, Said(out, err, 0).message), (3, BUSY))
        self.untouched(b, "b")
        b.unset("hang-bootc")
        out, err = p.communicate(timeout=20)
        self.assertEqual((p.returncode, json.loads(out.splitlines()[-1])["event"]), (0, "done"), err[-600:])
        self.assertEqual(b.plan("/dev/b", "empty").code, 0, "free again after the end")

    def test_two_installs_at_the_same_moment(self):
        for _ in range(3):
            b = self.box(("a", []), ("b", []))
            for d in ("/dev/a", "/dev/b"):
                b.plan(d, "empty")
            b.set("hang-bootc")
            two = [b.apply(d, "empty") for d in ("/dev/a", "/dev/b")]
            b.wait(lambda: b.ran("bootc") and any(p.poll() is not None for p in two), "one of them to be refused")
            b.unset("hang-bootc")
            codes = [(p.communicate(timeout=20), p.returncode)[1] for p in two]
            self.assertEqual(sorted(codes), [0, 3])
            self.untouched(b, "ab"[codes.index(3)])

    def test_a_window_that_comes_later_hears_everything(self):
        b, p = self.installing()
        p.stdout.close()  # the window is gone, with both ends of its pipes
        p.stderr.close()
        late = b.start("follow")
        lines = [json.loads(late.stdout.readline()) for _ in range(8)]
        self.assertEqual([x.get("step", x["event"]) for x in lines], ["plan", "awake", "check", "partition", "keys", "recovery_key", "mount", "install"])
        self.assertEqual(lines[0]["plan"]["disk"]["path"], "/dev/a")
        b.unset("hang-bootc")
        out, err = late.communicate(timeout=20)
        r = Said(out, err, late.returncode)
        self.assertEqual((lines[5]["key"], r.last["event"], r.last["result"]["recovery_key"]), (KEY, "done", KEY))
        self.assertIn("== install", err, "the log goes on in the later window too")
        self.assertEqual(p.wait(20), 0, "the install itself")
        # It stays until it was seen, for root only, and the key is nowhere else.
        again = b.call("follow")
        self.assertEqual(again.last["result"]["recovery_key"], KEY)
        kept = b.file("run/nizho-install/events")
        self.assertEqual(stat.S_IMODE(os.stat(kept).st_mode), 0o600)
        self.assertEqual([n for n, text in b.work().items() if KEY in text], ["events"])
        self.assertEqual([n for n, text in b.work().items() if "a long passphrase" in text], [])
        self.assertEqual(b.call("seen").code, 0)
        self.assertFalse(os.path.exists(kept))
        self.assertEqual(b.call("follow").events, [{"event": "none"}])

    def test_a_failed_install_keeps_its_message_and_key(self):
        b, p = self.installing()
        p.stdout.close()
        p.stderr.close()
        b.set("fail-bootc", "no space left")
        b.unset("hang-bootc")
        p.wait(20)
        r = b.call("follow")
        self.assertIn({"event": "recovery_key", "key": KEY}, r.events)
        self.assertEqual(r.last["event"], "error")
        self.assertIn("bootc failed", r.message)

    def test_an_installer_that_is_killed(self):
        b, p = self.installing()
        backend = b.pid(["/nizho-install", "apply"])
        os.kill(backend, signal.SIGKILL)
        p.wait(20)
        # bootc still writes to the disk: nothing else may start.
        self.assertEqual(b.plan("/dev/b", "empty").message, BUSY)
        late = b.start("follow")
        time.sleep(0.6)
        self.assertIsNone(late.poll(), "the disk is still being written")
        b.unset("hang-bootc")
        out, _ = late.communicate(timeout=20)
        self.assertEqual(json.loads(out.splitlines()[-1]), {"event": "error", "message": "The installer stopped without a result."})
        # What it left behind does not stop the next one, which has another disk.
        os.symlink("/dev/null", b.file("run/nizho-install/key"))
        self.assertEqual(b.plan("/dev/b", "empty").code, 0)
        self.assertEqual(b.apply("/dev/b", "empty").wait(30), 0)


class WhatIsOnTheDisk(Test):
    def refused(self, b, disk, mode, words):
        r = b.plan(disk, mode)
        self.assertEqual(r.code, 3, f"{mode} was offered: {r.out[-300:]} {r.err[-300:]}")
        self.assertIn(words, r.message)

    def test_data_that_no_tool_knows_is_not_an_empty_disk(self):
        new = "there is data on it that the installer does not know"
        for name, content in {
            "encrypted as a whole": [(0, noise(6 << 20))],
            "only its end": [(SIZE - (1 << 20), noise(4096))],
            "only the middle": [(SIZE // 33 * 16 // 4096 * 4096, noise(4096))],
            "one byte": [(77, b"x")],
        }.items():
            with self.subTest(name):
                b = self.box(("a", content))
                self.refused(b, "/dev/a", "empty", new)
                r = b.plan("/dev/a", "erase")
                self.assertEqual(r.code, 0, r.message)
                self.assertIn("There is data on this disk that the installer does not know", json.loads(r.out)["warnings"][0])

    def table(self, b, disk, script):
        subprocess.run(["sfdisk", "-q", "--no-reread", "--no-tell-kernel", b.file(f"dev/{disk}")], input=script, text=True, check=True)

    def test_an_empty_table_is_not_proof_of_an_empty_disk(self):
        for label in ("gpt", "dos"):
            with self.subTest(label):
                b = self.box(("a", []), ("b", [(5 << 30, b"LABELONE"), (SIZE // 2, noise(1 << 20))]))
                for d in "ab":
                    self.table(b, d, f"label: {label}\n")
                self.assertEqual(b.plan("/dev/a", "empty").code, 0, "an empty table on an empty disk")
                with open(b.file("dev/b"), "r+b") as f:
                    f.seek(2 << 20)
                    f.write(noise(4096))
                self.refused(b, "/dev/b", "empty", "there is data on it")
                if label == "gpt":
                    self.refused(b, "/dev/b", "free", "there is data on it")

    def test_a_disk_that_answers_with_errors_is_not_empty(self):
        b = self.box(("a", []))
        os.truncate(b.file("dev/a"), 20 * GIB)  # the second half cannot be read
        self.refused(b, "/dev/a", "empty", "could not read what is on this disk")


STEPS = ["systemd-repart", "systemd-repart-write", "systemd-cryptenroll", "cryptsetup", "mount", "bootc", "efibootmgr", "umount"]


class Attacks(Test):
    def test_the_window_is_killed_at_every_step(self):
        for step in STEPS:
            with self.subTest(step):
                b = self.box(("a", []))
                self.assertEqual(b.plan("/dev/a", "empty").code, 0)
                before = len(b.ran(step.removesuffix("-write")))
                b.set(f"hang-{step}")
                p = b.apply("/dev/a", "empty")
                b.wait(lambda: len(b.ran(step.removesuffix("-write"))) > before + (step == "systemd-repart-write"), f"{step} to start")
                p.stdout.close()
                p.stderr.close()
                b.unset(f"hang-{step}")
                self.assertEqual(p.wait(30), 0)
                r = b.call("follow")
                self.assertEqual((r.last["event"], r.last.get("result", {}).get("recovery_key")), ("done", KEY), r.message)

    def test_the_installer_is_killed_at_every_step_and_started_again(self):
        for step in STEPS:
            with self.subTest(step):
                b = self.box(("a", [(0, noise(4096))]))
                self.assertEqual(b.plan("/dev/a", "erase").code, 0)
                before = len(b.ran(step.removesuffix("-write")))
                b.set(f"hang-{step}")
                p = b.apply("/dev/a", "erase")
                b.wait(lambda: len(b.ran(step.removesuffix("-write"))) > before + (step == "systemd-repart-write"), f"{step} to start")
                os.kill(b.pid(["/nizho-install", "apply"]), signal.SIGKILL)
                b.unset(f"hang-{step}")
                p.wait(20)
                r = b.wait(lambda: (lambda r: r if r.code == 0 else None)(b.plan("/dev/a", "erase")), "the disk to be free again")
                again = b.apply("/dev/a", "erase")
                out, err = again.communicate(timeout=30)
                self.assertEqual(Said(out, err, again.returncode).last["event"], "done", err[-500:])
                self.assertEqual([n for n, text in b.work().items() if KEY in text], ["events"])
                self.assertEqual([n for n, text in b.work().items() if "a long passphrase" in text], [])

    def ends(self, *lies, tpm=False):
        """What the installer says at the end when these of its tools say success and did not do it."""
        b = self.box(("a", []))
        b.lies = lies
        b.state()
        self.assertEqual(b.plan("/dev/a", "empty", *["--tpm"] * tpm).code, 0)
        p = b.apply("/dev/a", "empty")
        out, err = p.communicate(timeout=30)
        self.assertNotIn(KEY, err, "the key is in the log")
        self.assertNotIn(KEY, b.work().get("install.log", ""))
        return b, Said(out, err, p.returncode)

    def test_a_recovery_key_that_does_not_open_the_disk(self):
        b, r = self.ends("key")
        self.assertEqual(r.message, "The recovery key that was made does not open the encrypted partition, so the install was stopped.")
        self.assertNotIn("recovery_key", [e["event"] for e in r.events], "a key that opens nothing was shown")
        self.assertEqual(b.ran("bootc"), [])
        self.assertEqual([n for n, text in b.work().items() if KEY in text], [])

    def test_a_chip_that_took_no_key(self):
        b, r = self.ends("chip", tpm=True)
        self.assertEqual(r.message, "The key for the TPM chip is not on the encrypted partition, so the install was stopped.")
        self.assertEqual([c for c in b.ran("cryptsetup") if "luksKillSlot" in c], [], "the one-time key was removed")
        b, r = self.ends(tpm=True)
        self.assertEqual((r.last["event"], len([c for c in b.ran("cryptsetup") if "luksKillSlot" in c])), ("done", 1), r.message)

    def test_a_system_that_was_not_written(self):
        for lie, words in (("shimx64.efi", "the start file of Nizho is not on the EFI partition"), ("ostree-1.conf", "the boot partition has nothing that starts Nizho")):
            with self.subTest(lie):
                _, r = self.ends(lie)
                self.assertEqual(r.last["event"], "error", "it said that Nizho is installed")
                self.assertTrue(r.message.startswith("The install finished, but a check afterwards failed: "), r.message)
                self.assertIn(words, r.message)

    def test_a_disk_that_is_pulled_out(self):
        b = self.box(("a", []), ("b", []))
        self.assertEqual(b.plan("/dev/a", "empty").code, 0)
        gone, b.disks = b.disks[0], b.disks[1:]
        b.state()
        p = b.apply("/dev/a", "empty")
        out, err = p.communicate(timeout=30)
        self.assertEqual(Said(out, err, 1).message, "The disk changed after the plan was made. Nothing was written; plan again.")
        self.assertIn("If it was unplugged, plug it in", b.plan("/dev/a", "empty").message)
        b.disks.insert(0, gone)
        b.state()
        b, p = self.installing()
        os.truncate(b.file("dev/a"), 0)
        b.set("fail-bootc", "Input/output error")
        b.unset("hang-bootc")
        out, err = p.communicate(timeout=30)
        said = Said(out, err, p.returncode)
        self.assertTrue(said.last["event"] == "error" and "bootc failed (exit 1)" in said.message, said.message)
        self.assertEqual(b.call("follow").message, said.message)

    def test_tools_that_are_missing_or_fail(self):
        for tool in ("sfdisk", "lsblk", "systemd-repart", "blkid", "udevadm", "wipefs"):
            with self.subTest(tool):
                b = self.box(("a", [(0, noise(4096))]), ("b", []))
                b.tool(tool, "#!/bin/sh\nexit 1\n")
                r = b.plan("/dev/a", "empty")
                self.assertEqual(r.code, 3, "a disk with data was offered as empty")

    def test_a_full_run_folder(self):
        size = ["--size", str(1 << 20), "--tmpfs", "/run"]
        plan = "nizho=/nizho-install; $nizho plan --disk /dev/a --mode empty --image oci:/iso/image --out /run/nizho-install/a.json > /box/plan || exit 9\n"
        run = f"$nizho apply --plan /run/nizho-install/a.json --disk /dev/a --size {SIZE} --mode empty --encrypt yes"
        fill = "cat /dev/zero > /run/fill 2>/dev/null\n"
        b = self.box(("a", []))
        out, err = b.start("sh", "-c", f"{plan}{fill}echo a long passphrase | {run}", run=size).communicate(timeout=60)
        self.assertEqual(Said(out, err, 1).last["event"], "error")
        self.untouched(b, "a")
        # It fills up while the install runs and nobody reads: the end and the key are still there for the next window.
        # Twice: the first time says how long the words are, the second time they end with their block of memory.
        more = ""
        for last in (f"wc -c < /run/nizho-install/events; exit", fill):
            b = self.box(("a", []))
            b.set("hang-umount")
            out, err = b.start("sh", "-c", f"""{plan.replace(" --out", f" --target-imgref x{more} --out")}(echo a long passphrase | {run}) > /dev/null 2>&1 & until grep -q '"umount"' /box/ran; do sleep 0.1; done
{last}
rm /box/hang-umount; wait; $nizho follow""", run=size).communicate(timeout=60)
            more = more or "x" * (4096 - int(out) % 4096 - 8)
        r = Said(out, err, 0)
        self.assertEqual((r.last["event"], r.last.get("result", {}).get("recovery_key")), ("done", KEY), r.message)

    def test_names_that_are_made_to_mislead(self):
        b = self.box(("a", []), ("b", []))
        names = ["A\nEverything is kept", "\u202ekcab", "\u0000\u001b[31mred", "<b>bold</b> " + "x" * 5000]
        for name in names:
            b.disks[0]["model"] = name
            b.state()
            r = b.call("probe")
            shown = json.loads(r.out)[0]["model"]
            self.assertTrue(len(shown) <= 64 and shown.isprintable() and "\u202e" not in shown, repr(shown)[:90])
            first = json.loads(b.plan("/dev/a", "empty").out)["review"][0]
            self.assertTrue(first.isprintable() and first.endswith("(48.0 GB, /dev/a)"), repr(first)[:90])
        # A serial number that looks like one of the installer's own words.
        for serial in ("--mode", "--disk", "--encrypt", "--plan", "a\nb"):
            b = self.box(("a", []), ("b", []))
            b.disks[0]["serial"] = serial
            b.state()
            r = b.plan("/dev/a", "empty")
            self.assertEqual(r.code, 0, f"{serial!r}: {r.message}")
            self.assertIn(b.apply("/dev/a", "empty", "a long passphrase", ("--serial", serial)).wait(30), (0, 2, 3))
            self.untouched(b, "b")

    def test_a_plan_is_not_written_just_anywhere(self):
        b = self.box(("a", []))
        os.symlink("/box/outside", b.file("run/link"))
        with open(b.file("box/outside"), "w") as f:
            f.write("mine")
        r = b.call("plan", "--disk", "/dev/a", "--mode", "empty", "--image", "oci:/iso/image", "--out", "/run/link", env=dict(os.environ, PKEXEC_UID="1000"))
        self.assertEqual(r.code, 2, r.message)
        with open(b.file("box/outside")) as f:
            self.assertEqual(f.read(), "mine")


class AnotherDisk(Test):
    CHANGED = "The disk changed after the plan was made. Nothing was written; plan again."

    def swap(self, first, second, mode, when=None):
        """Two disks of one size in a dock that gives no serial number: the first is planned, the second is there."""
        b = self.box(("a", first), ("b", second))
        r = b.plan("/dev/a", mode)
        self.assertEqual(r.code, 0, r.message)
        a, other = b.file("dev/a"), b.file("dev/b")
        with open(other, "rb") as f:
            f.seek(0)
            before = f.read(8 << 20)
        os.rename(a, a + ".out")
        os.rename(other, a)
        with open(other, "wb") as f:
            f.truncate(SIZE)
        p = b.apply("/dev/a", mode)
        out, err = p.communicate(timeout=30)
        with open(a, "rb") as f:
            self.assertEqual(f.read(8 << 20), before, "the other disk was written")
        r = Said(out, err, p.returncode)
        self.assertNotIn("partition", [e.get("step") for e in r.events])
        return r

    def test_an_empty_disk_changed_for_one_with_data(self):
        for what in ([(0, noise(4096))], [(3 << 20, noise(4096))]):
            self.assertEqual(self.swap([], what, "empty").message, self.CHANGED)

    def test_an_erased_disk_changed_for_another_one(self):
        self.assertEqual(self.swap([(0, noise(4096))], [(0, noise(4096))], "erase").message, self.CHANGED)


if __name__ == "__main__":
    unittest.main()
