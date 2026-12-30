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


def real(tool):
    """Where this computer has the real tool: sfdisk is in /usr/sbin on Ubuntu, in /usr/bin on Fedora."""
    return shutil.which(tool, path="/usr/bin:/usr/sbin")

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
    if "PARTN" in args:
        print(1)
    elif "-bdJ" in args:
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
        subprocess.run([SFDISK, "--no-reread", "--no-tell-kernel", "-q", disk], input=table, text=True, check=True)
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
elif name in ("bootc", "bootupctl"):
    for f in ["loader/entries/ostree-1.conf"] if name == "bootc" else ["efi/EFI/fedora/shimx64.efi"]:
        if os.path.basename(f) not in box["lies"]:
            os.makedirs(os.path.dirname(f"{args[-1]}/boot/{f}"), exist_ok=True)
            open(f"{args[-1]}/boot/{f}", "w").write("x")
elif name == "efibootmgr":
    print(f"BootOrder: 0001\nBoot0001* Nizho\tHD(1,GPT,{box['esp']},0x800,0x12c000)/\\EFI\\fedora\\shimx64.efi")
'''.replace("SFDISK", repr(real("sfdisk")))
TOOLS = "lsblk findmnt systemd-inhibit systemd-repart systemd-cryptenroll cryptsetup mount umount efibootmgr udevadm partx blockdev blkid bootc bootupctl chcon df dmsetup".split()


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

    def apply(self, disk, mode, secret="a long passphrase", serial=(), **kw):
        p = self.start("apply", "--plan", f"/run/nizho-install/{os.path.basename(disk)}.json", "--disk", disk, "--size", str(SIZE), *serial, "--mode", mode, "--encrypt", "yes", **kw)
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
    if not os.access(BIN, os.X_OK) and not os.environ.get("CI"):
        raise unittest.SkipTest("needs the built backend: cargo build --manifest-path nizho-install/Cargo.toml")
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

    def test_the_folder_under_the_efi_partition_gets_its_label(self):
        """bootc labels /boot but skips mount points, so the folder kept no label (unlabeled_t, seen on an installed disk)
        and SELinux refused it to systemd-logind at every start. An install does not fail for it."""
        for words in (None, "no such label"):
            b = self.box(("a", []))
            b.plan("/dev/a", "empty")
            if words:
                b.set("fail-chcon", words)
            p = b.apply("/dev/a", "empty")
            out, err = p.communicate(timeout=20)
            self.assertEqual((p.returncode, json.loads(out.splitlines()[-1])["event"]), (0, "done"), err[-600:])
            folder = "/run/nizho-install/target/boot/efi"
            self.assertEqual(b.ran("chcon"), [["chcon", "system_u:object_r:boot_t:s0", folder]])
            ran = b.ran()
            self.assertLess(ran.index(b.ran("chcon")[0]), next(i for i, c in enumerate(ran) if c[0] == "mount" and c[-1] == folder),
                            "after the mount it would be the partition's own folder")
            self.assertEqual("no such label" in err, bool(words))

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


class StartList(Test):
    """The computer's own start list, kept in /box/list by a stand-in that can refuse, as efibootmgr shows it."""
    EFIBOOTMGR = r'''#!/usr/bin/python3 -I
import json, os, sys
args = sys.argv[1:]
with open("/box/ran", "a") as f:
    f.write(json.dumps(["efibootmgr"] + args) + "\n")
word = lambda n: args[args.index(n) + 1]
entries, order, kept = json.load(open("/box/list"))
if os.path.exists("/box/list-gone"):
    sys.exit("EFI variables are not supported on this system.")
end = None
if args != ["-v"] and os.path.exists("/box/list-read-only"):
    sys.exit("Could not prepare Boot variable: Read-only file system")
if "--create" in args or "--create-only" in args:
    if len(entries) + kept >= (int(open("/box/list-room").read()) if os.path.exists("/box/list-room") else 99):
        sys.exit("Could not prepare Boot variable: No space left on device")
    if not os.path.exists("/box/list-forgets"):
        num = min({f"{n:04X}" for n in range(1, 99)} - {e[0] for e in entries})
        entries.append([num, word("--label"), json.load(open("/box/state.json"))["esp"], word("--loader")])
        if "--create" in args and os.path.exists("/box/order-refused"):
            end = 6
        elif "--create" in args and not os.path.exists("/box/order-forgets"):
            order.insert(0, num)
elif "--delete-bootnum" in args:
    kept += os.path.exists("/box/list-keeps-room")
    entries = [e for e in entries if e[0] != word("--bootnum")]
    order = [n for n in order if n != word("--bootnum")]
elif "--bootorder" in args and not os.path.exists("/box/order-forgets"):
    order = word("--bootorder").split(",")
json.dump([entries, order, kept], open("/box/list", "w"))
if end:
    print("Could not add entry to BootOrder: No space left on device", file=sys.stderr)
    sys.exit(end)
print("BootOrder: " + ",".join(order) if order else "No BootOrder is set; firmware will attempt recovery")
for num, label, part, path in entries:
    print(f"Boot{num}* {label}\tHD(1,GPT,{part},0x800,0x12c000)/{path}")
'''
    FILES = r'''#!/usr/bin/python3 -I
import json, os, subprocess, sys
args = sys.argv[1:]
name = os.path.basename(sys.argv[0])
with open("/box/ran", "a") as f:
    f.write(json.dumps([name] + args) + "\n")
def put(*files):
    for f in files:
        os.makedirs(os.path.dirname(f"{args[-1]}/boot/{f}"), exist_ok=True)
        open(f"{args[-1]}/boot/{f}", "w").write("x")
if name == "bootc":
    put("loader/entries/ostree-1.conf")
else:
    put("efi/EFI/fedora/shimx64.efi", *["efi/EFI/BOOT/BOOTX64.EFI"] * (not os.path.exists("/box/no-spare")))
'''
    LOADER = "\\EFI\\fedora\\shimx64.efi"
    WINDOWS = ["0001", "Windows Boot Manager", "5a6b7c8d-0000-4000-8000-000000000001", "\\EFI\\Microsoft\\Boot\\bootmgfw.efi"]
    # What an earlier Nizho left on the disk that is installed to, on another one, and on one that is not there now.
    HERE, OTHER, AWAY = (f"5a6b7c8d-0000-4000-8000-00000000000{n}" for n in (2, 3, 4))

    def install(self, *how, entries=(WINDOWS,), order=None, mode="empty", disks=(("a", []),), ids=None):
        b = self.box(*disks)
        for name, id in (ids or {}).items():
            subprocess.run(["sfdisk", "--no-reread", "--no-tell-kernel", "-q", b.file(f"dev/{name}")], input=f"label: gpt\nsize=600M, uuid={id}\n", text=True, check=True)
        b.tool("efibootmgr", self.EFIBOOTMGR)
        b.tool("bootc", self.FILES)
        b.tool("bootupctl", self.FILES)
        b.set("list", json.dumps([list(entries), [e[0] for e in entries] if order is None else order, 0]))
        plan = b.plan("/dev/a", mode)
        self.assertEqual(plan.code, 0, plan.message)
        self.said = json.loads(plan.out)["warnings"]
        for h in how:
            b.set(*h.split("="))
        p = b.apply("/dev/a", mode)
        out, err = p.communicate(timeout=30)
        return b, Said(out, err, p.returncode)

    def nizho(self, num, where):
        return [num, "Nizho", where, self.LOADER]

    def in_place(self, r, num):
        self.assertEqual(r.last["event"], "done", r.message)
        self.assertEqual((r.last["result"]["boot_entry"], r.last["result"]["start_note"]), (f"Boot{num} Nizho", None))

    def entries(self, b):
        with open(b.file("box/list")) as f:
            return [e[:2] for e in json.load(f)[0]]

    def order(self, b):
        with open(b.file("box/list")) as f:
            return json.load(f)[1]

    def test_a_list_that_takes_nizho_gets_one_entry_and_no_trial(self):
        # The room of an entry that was deleted comes back only after a restart on much firmware.
        b, r = self.install("list-room=2", "list-keeps-room")
        self.in_place(r, "0002")
        self.assertEqual((self.entries(b), self.order(b)), ([["0001", "Windows Boot Manager"], ["0002", "Nizho"]], ["0002", "0001"]))
        self.assertEqual([c[1] for c in b.ran("efibootmgr") if c[1:] != ["-v"]], ["--create"])
        # bootc would stop the whole install where the list refuses the entry, and would delete those of other disks.
        self.assertEqual(b.ran("bootc")[0][b.ran("bootc")[0].index("--bootloader") + 1], "none")

    def test_an_earlier_nizho_of_this_disk_is_replaced_and_one_of_another_disk_stays(self):
        old = [self.WINDOWS, self.nizho("0002", self.HERE), self.nizho("0003", self.OTHER), self.nizho("0004", self.AWAY)]
        disks, ids = (("a", []), ("b", [])), {"a": self.HERE, "b": self.OTHER}
        b, r = self.install(entries=old, mode="erase", disks=disks, ids=ids)
        self.in_place(r, "0005")
        self.assertEqual((self.order(b), len(self.entries(b))), (["0005", "0001", "0003", "0004"], 4))
        self.assertEqual([w for w in self.said if "earlier Nizho" in w], [
            "The start option of an earlier Nizho install will be replaced.",
            "An earlier Nizho install has a start option with the same name. It stays, so the computer's boot menu can show Nizho more than once."])
        # The same partition on two disks (a copy of a disk): which of them the entry starts is not known.
        b, r = self.install(entries=old[:2], mode="erase", disks=disks, ids={"a": self.HERE, "b": self.HERE})
        self.in_place(r, "0003")
        self.assertEqual(self.order(b), ["0003", "0001", "0002"])

    def test_a_full_list_drops_the_entry_of_an_earlier_nizho(self):
        old = [self.WINDOWS, self.nizho("0002", self.HERE)]
        b, r = self.install("list-room=2", entries=old, mode="erase", ids={"a": self.HERE})
        self.in_place(r, "0002")
        self.assertEqual(self.order(b), ["0002", "0001"])
        # One of another disk is not dropped for it.
        b, r = self.install("list-room=2", entries=[self.WINDOWS, self.nizho("0002", self.AWAY)], mode="erase", ids={"a": self.HERE})
        self.finished(r, self.NONE)
        self.assertEqual(self.order(b), ["0001", "0002"])

    def test_the_order_is_changed_when_an_earlier_nizho_made_room_for_it(self):
        b, r = self.install("order-refused", entries=[self.WINDOWS, self.nizho("0002", self.HERE)], mode="erase", ids={"a": self.HERE})
        self.in_place(r, "0003")
        self.assertEqual((self.order(b), len(self.entries(b))), (["0003", "0001"], 2))

    NONE = "but the computer's own start list has no entry for it, so the computer may not start Nizho by itself."
    LEFT_OUT = "but it was not found in the computer's start order, so the computer may not start Nizho by itself."
    UNREAD = "but the computer's own start list could not be read, so it is not known whether the computer starts Nizho by itself."

    def finished(self, r, words):
        """An install that ended well, with this said about the start list, and no word that Nizho's option is in place."""
        self.assertEqual(r.last["event"], "done", r.message)
        done = r.last["result"]
        self.assertEqual((done["boot_entry"], done["recovery_key"]), (None, KEY))
        self.assertTrue(done["start_note"].startswith("Nizho is on the disk, " + words), done["start_note"])
        self.assertIn("pick the disk Dock, 48.0 GB", done["start_note"])
        return done

    def test_a_list_that_does_not_take_nizho_is_not_a_failed_install(self):
        for how in ("list-room=1", "list-forgets", "list-read-only"):
            with self.subTest(how):
                b, r = self.install(how)
                self.assertIn("1 earlier entries kept", self.finished(r, self.NONE)["firmware"])
                self.assertEqual(self.entries(b), [["0001", "Windows Boot Manager"]])

    def test_a_list_that_can_not_be_read_is_not_called_empty(self):
        _, r = self.install("list-gone")
        # Nothing is said about the others either.
        self.assertEqual(self.finished(r, self.UNREAD)["firmware"], "")

    def test_an_entry_the_computer_does_not_try_is_not_called_in_place(self):
        for how in ("order-refused", "order-forgets"):
            for order in (["0001"], []):
                with self.subTest(how=how, order=order):
                    b, r = self.install(how, order=order)
                    self.assertIn("1 earlier entries kept", self.finished(r, self.LEFT_OUT)["firmware"])
                    self.assertEqual((self.entries(b)[1:], self.order(b)), ([["0002", "Nizho"]], order))

    def test_nothing_is_said_about_the_boot_menu_without_the_spare_start_file(self):
        _, r = self.install("list-room=1", "no-spare")
        self.assertNotIn("boot menu", r.last["result"]["start_note"])
        self.assertIn("pick the file \\EFI\\fedora\\shimx64.efi", r.last["result"]["start_note"])


class ADiskThatDoesNotAnswer(Test):
    WORDS = "This disk did not answer, so Nizho cannot be installed on it."

    def stuck(self, tool, words):
        """Two empty disks. This tool never comes back when it is asked about the first one."""
        b = self.box(("a", []), ("b", []))
        body = TOOL if tool in TOOLS else f'#!/bin/sh\nexec {real(tool)} "$@"\n'
        b.tool(f"{tool}-then", body.replace("os.path.basename(sys.argv[0])", repr(tool)))
        b.tool(tool, f'#!/bin/sh\ncase "$*" in {words}) echo "$$" >> /box/stuck; exec sleep 1000;; esac\nexec /bin-box/{tool}-then "$@"\n')
        return b

    def soon(self, b, *args):
        env = dict(os.environ, NIZHO_INSTALL_WAIT="2")
        begun = time.monotonic()
        r = b.call(*args, env=env)
        self.assertLess(time.monotonic() - begun, 8, args)
        return r

    def times(self, b):
        with open(b.file("box/stuck")) as f:
            return len(f.read().split())

    def test_a_disk_that_never_answers_can_not_be_chosen(self):
        b = self.stuck("sfdisk", "*/dev/a*")
        a, other = json.loads(self.soon(b, "probe").out)
        self.assertEqual((a["silent"], a["partitions"], other["silent"], other["fs"]), (True, [], False, None))
        plan = lambda disk, mode: self.soon(b, "plan", "--disk", disk, "--mode", mode, "--image", "oci:/iso/image", "--out", "/run/nizho-install/p.json")
        for mode in ("empty", "erase", "free"):
            r = plan("/dev/a", mode)
            self.assertEqual(r.code, 3)
            self.assertIn(self.WORDS, r.message)
        r = plan("/dev/b", "empty")
        self.assertEqual(r.code, 0, r.message)
        self.assertIn("Another disk (Dock, 48.0 GB) did not answer. What is on it is not known.", json.loads(r.out)["warnings"])
        item = lambda r, id: next(i for i in json.loads(r.out)["items"] if i["id"] == id)
        r = self.soon(b, "check")
        self.assertEqual((item(r, "disk:/dev/a")["status"], item(r, "disk:/dev/b")["status"]), ("action", "fine"))
        self.assertIn(self.WORDS, item(r, "disk:/dev/a")["action"])
        self.assertEqual(item(r, "bitlocker")["status"], "unknown")
        self.assertEqual(self.times(b), 1, "every page waits for it again")
        self.assertEqual(b.wait(lambda: b.pid(["sleep"]) is None or None, "the tool to be ended"), True)

    def test_a_tool_that_never_answers_ends_the_question(self):
        b = self.stuck("lsblk", "*SERIAL*")
        r = self.soon(b, "probe")
        self.assertEqual((r.code, r.message), (1, "lsblk did not answer in time"))
        b = self.stuck("systemd-repart", "*--dry-run=yes*")
        r = self.soon(b, "plan", "--disk", "/dev/a", "--mode", "empty", "--image", "oci:/iso/image", "--out", "/run/nizho-install/p.json")
        self.assertEqual((r.code, r.message), (3, "systemd-repart did not answer in time. Nothing was written. Go back and pick another option or disk."))

    def test_writing_and_what_follows_has_no_limit(self):
        b = self.box(("a", []))
        self.assertEqual(b.plan("/dev/a", "empty").code, 0)
        for t in ("systemd-repart-write", "cryptsetup", "mount", "bootc", "efibootmgr", "umount"):
            b.set(f"hang-{t}")
        p = b.apply("/dev/a", "empty", env=dict(os.environ, NIZHO_INSTALL_WAIT="1"))
        for t in ("systemd-repart-write", "cryptsetup", "mount", "bootc", "efibootmgr", "umount"):
            before = len(b.ran(t.removesuffix("-write")))
            b.wait(lambda: len(b.ran(t.removesuffix("-write"))) >= max(1, before), t)
            time.sleep(1.5)
            self.assertIsNone(p.poll(), t)
            b.unset(f"hang-{t}")
        out, err = p.communicate(timeout=30)
        self.assertEqual(Said(out, err, p.returncode).last["event"], "done", err[-400:])


class TheChip(Test):
    TESTED = "/run/nizho-install/chip-test"
    WORKS = {"works": True, "why": None}

    def chip(self, tool=None, body=None):
        b = self.box(("a", []))
        if tool:
            b.tool(tool, TOOL.replace(f'elif name == "{tool}":', f'elif name == "{tool}" and {body}\nelif name == "{tool}":'))
        return b

    def test_a_chip_is_tried_out_in_memory_before_a_pin_is_offered(self):
        b = self.chip()
        for _ in "first", "again":
            self.assertEqual(json.loads(b.call("chip").out), self.WORKS)
            shutil.rmtree(b.file("run/nizho-install"))
        for name, *args in b.ran():
            self.assertNotIn("/dev/a", args)
            self.assertIn(name, ("tpm2", "cryptsetup", "systemd-cryptenroll"))
        opened = [c for c in b.ran("systemd-cryptenroll") if "--unlock-tpm2-device=auto" in c]
        self.assertEqual(opened, [["systemd-cryptenroll", "--unlock-tpm2-device=auto", "--recovery-key", f"{self.TESTED}/disk"]] * 2)
        self.assertEqual(os.path.exists(b.file("run/nizho-install/chip-test")), False)
        self.untouched(b, "a")

    def test_a_chip_that_fails_the_test_gets_no_pin_and_nothing_is_written(self):
        opening = "any(a.startswith('--unlock-tpm2') for a in args)"
        for says, words in (("TPM is in dictionary attack lock-out mode.", "refuses every PIN now"), ("Failed to unseal secret using TPM2: No locks available", "refuses every PIN now"), ("State not recoverable", "did not work, so a PIN is not offered")):
            with self.subTest(says):
                b = self.chip("systemd-cryptenroll", f"{opening}:\n    sys.exit({says!r})")
                r = json.loads(b.call("chip").out)
                self.assertEqual(r["works"], False)
                self.assertIn(words, r["why"])
                self.assertEqual(b.plan("/dev/a", "empty", "--tpm").code, 0)
                p = b.apply("/dev/a", "empty", "481592")
                out, err = p.communicate(timeout=30)
                r = Said(out, err, p.returncode)
                self.assertTrue(r.message.endswith("Nothing was written. Start over and use a disk password."), r.message)
                self.assertNotIn("partition", [e.get("step") for e in r.events])
                self.untouched(b, "a")
                self.assertNotIn("481592", err + b.work()["install.log"])

    def test_a_chip_that_does_not_open_the_new_disk_stops_the_install(self):
        b = self.chip("systemd-cryptenroll", "args[-1].endswith('chip-test/header'):\n    sys.exit('State not recoverable')")
        self.assertEqual(b.plan("/dev/a", "empty", "--tpm").code, 0)
        p = b.apply("/dev/a", "empty", "481592")
        out, err = p.communicate(timeout=30)
        r = Said(out, err, p.returncode)
        self.assertEqual(r.message, "It could not be shown that this computer's chip opens the new disk with the PIN, so the install was stopped. Start the install again and use a disk password.")
        self.assertEqual((b.ran("bootc"), [e for e in r.events if e["event"] == "recovery_key"]), ([], []))
        self.assertEqual([c for c in b.ran("cryptsetup") if "luksKillSlot" in c], [], "the one-time key was removed")


class Layouts(Test):
    """Disks as people have them: a real partition table in a file. What is in the partitions, and on the EFI partition,
    comes from stand-ins. Every one is installed to, or refused with words that hold."""
    ESP, MSR, DATA, RECOVERY = "C12A7328-F81F-11D2-BA4B-00A0C93EC93B", "E3C9E316-0B5C-4DB8-817D-F92DF00215AE", "EBD0A0A2-B9E5-4433-87C0-68B6B72699C7", "DE94BBA4-06D1-4D40-A16A-BFD50179D6AC"
    LINUX, HOME, LDM_META, LDM_DATA = "0FC63DAF-8483-4772-8E79-3D69D8477DE4", "933AC7E1-2EB4-4F13-B844-0E14E2AEF915", "5808C8AA-7E8F-42E0-85D2-E1E90434CFB3", "AF9B60A0-1431-4F62-BC68-3311714A69AD"
    BLKID = """#!/usr/bin/python3 -I
import json, sys
fs = json.load(open("/box/fs.json")).get(sys.argv[-1])
print("TYPE=" + fs) if fs else sys.exit(2)
"""
    MOUNT = r"""#!/usr/bin/python3 -I
import json, os, sys
with open("/box/ran", "a") as f:
    f.write(json.dumps(["mount"] + sys.argv[1:]) + "\n")
os.makedirs(f"{sys.argv[-1]}/ostree/deploy/default/deploy/abc.0" if "vfat" not in sys.argv else sys.argv[-1], exist_ok=True)
for f in json.load(open("/box/esp.json")).get(sys.argv[-2], []):
    os.makedirs(os.path.dirname(f"{sys.argv[-1]}/{f}"), exist_ok=True)
    open(f"{sys.argv[-1]}/{f}", "w").write(f)
"""
    # In the free space the real one makes the plan. It has no mkfs.xfs to ask for on every computer: a dry run does not need it.
    REPART = """#!/bin/sh
case "$*" in *--empty=refuse*--dry-run=no*|*--dry-run=no*--empty=refuse*) exit 1;; *--empty=refuse*) ;; *) exec /bin-box/repart-stand-in "$@";; esac
for a; do case $a in --definitions=*) cp -r "${a#*=}" /tmp/defs; sed -i /^Format=/d /tmp/defs/*;; esac; last=$a; done
exec /usr/bin/systemd-repart --dry-run=yes --discard=no --seed=random --definitions=/tmp/defs --empty=refuse --json=short --no-pager "$last"
"""
    WINDOWS_FILES = ["EFI/Microsoft/Boot/bootmgfw.efi", "EFI/BOOT/BOOTX64.EFI"]

    def disk(self, table, fs, esp=(), whole=None, content=()):
        """`table` for sfdisk, `fs`: what is in each partition, `esp`: files on the first one."""
        b = self.box(("a", list(content)), ("b", []))
        path = b.file("dev/a")
        if table:
            subprocess.run(["sfdisk", "--no-reread", "--no-tell-kernel", "-q", path], input=table, text=True, check=True)
        b.disks[0]["fstype"] = whole
        b.state()
        b.set("fs.json", json.dumps({f"/dev/a{n}": f for n, f in fs.items()}))
        b.set("esp.json", json.dumps({"/dev/a1": list(esp)}))
        b.tool("blkid", self.BLKID)
        b.tool("mount", self.MOUNT)
        b.tool("df", "#!/bin/sh\necho '1B-blocks Avail'; echo 272629760 200000000\n")
        b.tool("repart-stand-in", TOOL.replace("os.path.basename(sys.argv[0])", "'systemd-repart'"))
        b.tool("systemd-repart", self.REPART)
        return b

    def refused(self, b, mode, *words):
        r = b.plan("/dev/a", mode)
        self.assertEqual(r.code, 3, r.out)
        for w in words:
            self.assertIn(w, r.message)
        return r.message

    def planned(self, b, mode):
        r = b.plan("/dev/a", mode)
        self.assertEqual(r.code, 0, r.message)
        return json.loads(r.out)

    def erased(self, b):
        p = b.apply("/dev/a", "erase")
        out, err = p.communicate(timeout=30)
        self.assertEqual(Said(out, err, p.returncode).last["event"], "done", err[-500:])

    GPT = "label: gpt\n"
    WIN = f"size=260M, type={ESP}\nsize=16M, type={MSR}\nsize=4G, type={DATA}\n"

    def test_erase_with_bitlocker_on_the_disk(self):
        for esp, whose in ((self.WINDOWS_FILES, "Windows is on this disk. Erasing deletes Windows and all of its files."), ((), "Windows files are on this disk. Erasing deletes them.")):
            b = self.disk(self.GPT + self.WIN, {1: "vfat", 3: "BitLocker"}, esp)
            p = self.planned(b, "erase")
            self.assertEqual((p["disk"]["bitlocker"], p["disk"]["lock"], p["lock"]), (["/dev/a3"], "yes", "no"))
            self.assertIn(whose + " Don't count on the BitLocker recovery key to bring them back.", p["warnings"])
            self.assertEqual([w for w in p["review"] + p["warnings"] if "keep" in w.lower() or "locks this disk" in w], [], "a promise about files that go")
            self.erased(b)
        # Of another disk nothing is said to go.
        self.refused(b, "empty", "This disk has partitions on it.")

    def test_windows_and_another_linux(self):
        if not os.path.exists("/usr/bin/systemd-repart"):
            self.skipTest("NOT TESTED: systemd-repart is not installed")
        linux = lambda vendor, kind: self.disk(self.GPT + self.WIN.replace("size=4G", "size=2G") + f"size=2G, type={kind}\n", {1: "vfat", 3: "ntfs", 4: "ext4"}, [*self.WINDOWS_FILES, f"EFI/{vendor}/shimx64.efi"])
        # systemd-repart would take the partition for its own: refused before anything is written, with the way out.
        b = linux("ubuntu", self.LINUX)
        self.refused(b, "free", "A partition of another Linux or of an earlier Nizho is on this disk (/dev/a4), and the installer can't tell it apart from its own. Nothing was written.")
        self.assertIn("Erasing deletes Windows and all of its files.", self.planned(b, "erase")["warnings"][0])
        # A partition of a kind Nizho does not make.
        for vendor, own in (("ubuntu", False), ("fedora", True)):
            with self.subTest(vendor):
                p = self.planned(linux(vendor, self.HOME), "free")
                self.assertIn("Another Linux system is on this disk. It is left as it is.", p["warnings"])
                self.assertEqual([k["node"] for k in p["kept"]], ["/dev/a1", "/dev/a2", "/dev/a3", "/dev/a4"])
                self.assertTrue(p["windows_in_menu"])
                self.assertEqual("New" in p["esp_choice"], own, "the folder of another system with our name must not be written into")

    def test_an_old_table_with_three_systems(self):
        table = "label: dos\nsize=4G, type=7\nsize=4G, type=83\nsize=16G, type=5\nsize=4G, type=83\nsize=4G, type=82\n"
        b = self.disk(table, {1: "ntfs", 2: "ext4", 5: "ext4", 6: "swap"})
        said = self.refused(b, "free", "This disk is set up the old way (MBR), and Nizho can't share it. To keep what is on it, pick another disk.")
        self.assertNotIn("MBR2GPT", said, "Microsoft's tool converts a disk of Windows alone, with three partitions at most")
        self.assertIn("Erasing deletes them.", self.planned(b, "erase")["warnings"][0])
        self.erased(b)
        b = self.disk("label: dos\nsize=100M, type=7\nsize=4G, type=7\n", {1: "ntfs", 2: "ntfs"})
        self.refused(b, "free", "MBR2GPT")

    def test_a_windows_dynamic_disk(self):
        gpt = f"size=1M, type={self.LDM_META}\nsize=127M, type={self.MSR}\nsize=4G, type={self.LDM_DATA}\n"
        for table in (self.GPT + f"size=260M, type={self.ESP}\n" + gpt, "label: dos\nsize=40G, type=42\n"):
            b = self.disk(table, {1: "vfat"} if "gpt" in table else {}, self.WINDOWS_FILES)
            said = self.refused(b, "free", "Windows uses this disk as a dynamic disk, so Nizho can't be installed next to what is on it.")
            self.assertNotIn("MBR2GPT", said)
            p = self.planned(b, "erase")
            self.assertTrue(p["disk"]["has_windows"])
            self.assertIn("This is a Windows dynamic disk. If a volume on it also uses another disk, its files there can be lost too.", p["warnings"])
            self.erased(b)

    def test_what_is_left_of_a_raid_set(self):
        linux, intel = bytearray(4096), b"Intel Raid ISM Cfg Sig. 1.2.02".ljust(512, b"\0")
        linux[:24] = b"".join(n.to_bytes(4, "little") for n in (0xA92B4EFC, 0, 90, 0, 0, 1))
        for kind, content in (("linux_raid_member", (SIZE // 65536 - 1) * 65536), ("isw_raid_member", SIZE - 1024)):
            with self.subTest(kind):
                b = self.disk(None, {}, whole=None, content=[(content, bytes(linux) if kind[0] == "l" else intel)])
                self.refused(b, "empty", "This disk holds data (a RAID member) without a partition table.")
                p = self.planned(b, "erase")
                self.assertIn("This disk is marked as part of a RAID set. Files on the set's other disks can be lost with it.", p["warnings"])
                self.erased(b)
                # Seen through the set: its partitions are there too.
                b = self.disk(self.GPT + self.WIN, {1: "vfat", 3: "ntfs"}, self.WINDOWS_FILES, whole=kind)
                self.refused(b, "free", "This disk is marked as part of a RAID set, so Nizho cannot be installed next to what is on it.")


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

    def test_a_disk_with_another_number_of_its_own(self):
        """Same size, same serial number (some docks give every disk their own), same content: only the WWN differs."""
        NOW = TOOL.replace('"serial": d["serial"]', '"serial": d["serial"], "wwn": d.get("wwn")')
        numbers = lambda b, wwn: (b.disks[0].update(serial="DOCK-1", wwn=wwn), b.state())
        for now, ended in (("0x5000c500a1b2c3d4", "done"), ("0x5000c500ffffffff", "error"), (None, "error")):
            with self.subTest(now):
                b = self.box(("a", []))
                b.tool("lsblk", NOW)
                numbers(b, " 0x5000c500a1b2c3d4")
                self.assertEqual(b.plan("/dev/a", "empty").code, 0)
                numbers(b, now)
                p = b.apply("/dev/a", "empty", serial=("--serial", "DOCK-1"))
                out, err = p.communicate(timeout=30)
                r = Said(out, err, p.returncode)
                self.assertEqual(r.last["event"], ended, r.message)
                if ended == "error":
                    self.assertEqual(r.message, "/dev/a is no longer the disk that was planned (another size, serial number or disk number). Nothing was written; plan again.")
                    self.untouched(b, "a")
        # The window says which disk was confirmed; the plan in the file is for another one.
        b = self.box(("a", []))
        numbers(b, "0x5000c500a1b2c3d4")
        self.assertEqual(b.plan("/dev/a", "empty").code, 0)
        p = b.apply("/dev/a", "empty", serial=("--serial", "DOCK-1", "--wwn", "0x5000c500ffffffff"))
        out, err = p.communicate(timeout=30)
        self.assertIn("is not the disk that was confirmed", Said(out, err, 0).message)


if __name__ == "__main__":
    unittest.main()
