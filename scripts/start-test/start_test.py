#!/usr/bin/env python3
"""Start a new Nizho image the way a user's computer gets it, before anyone else does.

    start_test.py --disk DISK --image IMAGE --tag TAG --digest NEW --old-digest OLD --ovmf-code F --ovmf-vars F
                  --out DIR [--test-key PUB]

DISK holds the version people have now (install-disk.sh). Run as root; needs KVM, vsock, qemu, socat, ssh.
  1. the version people have now starts; an account is made with nizho-oobe-apply; it restarts and signs in
  2. `bootc switch` to the new version. The computer's own signature rule decides. With --test-key (test branches
     only) the switch must first be refused, then the test key is added for this one tag, inside the machine
  3. restart: the new version must run, sign in at the login screen, and keep running (judge() has the list)
  4. `bootc rollback`, restart: the old version must run again and the user's file must still be there
  5. `bootc rollback` once more, restart: the new version again. It must be able to update itself: its update service runs
     for real, refuses a next version signed with an unknown key, downloads it once the key is known (next_version.py),
     and after one more restart the computer runs that next version
Faults of the version people have now are noted, never a reason to fail: otherwise a broken version could not be
replaced by its repair.

DIR gets summary.md, result.json, screenshots and logs of the test machine. result.json has "passed", and "digest" as
the machine itself reported it. The machine's account, name and password are made up for the run.
Exit codes: 0 passed; 1 not passed; 2 wrong arguments. Tests with a made-up machine: scripts/test-start-test.py.
"""
import argparse
import base64
import collections
import json
import re
import secrets
import shutil
import struct
import subprocess
import sys
import tempfile
import time
import zlib
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
sys.dont_write_bytecode = True
import next_version  # noqa: E402  (python3 -I leaves this folder out of the search)

QMP = HERE.parent / "live-iso" / "qmp.py"
USER = "tester"
KEPT = "/home/tester/start-test.txt"
SITES = ("fedoraproject.org", "example.com")
DESKTOP = {"kwin_wayland": "the window manager", "plasmashell": "the desktop", "dock": "the dock"}
# What updates a computer, and the note it leaves only after a run that did not fail and was not skipped.
UPDATER = "bootc-fetch-apply-updates"
CHECK = "/usr/libexec/nizho-upgrade check"
STAMP = "/var/lib/nizho-update/last-success"
# What nizhod says when each of its settings is in place (nizhod/src/ipc/interface.rs).
PRIVACY = {"DnsStatus": ("Encrypted", "encrypted name lookup"), "Firewall": ("true", "the firewall's zone"),
           "MacRandomization": ("true", "the made-up network address"), "HostnamePrivacy": ("true", "the neutral name"),
           "Ipv6Privacy": ("true", "temporary IPv6 addresses"), "SandboxStatus": ("Active", "the browser's sandbox")}
# Where the bar and the dock are on the screen. On pictures of Nizho in a virtual machine (December 2026) 4 to 7 percent of
# the pixels there were edges for the bar and 2.4 to 3.3 for the dock; on our wallpapers alone it is under 0.2.
BAR, DOCK, DRAWN = (0, 0, 1, 0.04), (0.25, 0.89, 0.75, 1), 1.0
# The opened launcher changed 24 percent of such a picture. Without it, two pictures a minute apart differed by under 1 percent.
OPENED = 5.0
MINUTE = 60


class Failed(Exception):
    """The new version did not pass."""


# ---- judging: pure functions --------------------------------------------------------------------

def parse_facts(text):
    facts = {"failed": set()}
    for line in text.splitlines():
        name, sep, value = line.partition("=")
        if sep and name == "failed":
            facts["failed"].add(value.strip())
        elif sep:
            facts[name] = value.strip()
    return facts


def desktop_missing(facts):
    return [what for name, what in DESKTOP.items() if not facts.get("pid." + name)]


def privacy_missing(facts):
    return [f"{what} ({name} is {facts.get('nizhod.' + name) or 'unknown'})"
            for name, (good, what) in PRIVACY.items() if facts.get("nizhod." + name) != good]


def greenboot_done(facts):
    """greenboot looked at this start: its service ran and ended."""
    return facts.get("greenboot-healthcheck.ActiveState") in ("active", "inactive", "failed") \
        and facts.get("greenboot-healthcheck.ExecMainStartTimestampMonotonic", "0") not in ("", "0")


def judge(first, second, old_failed):
    """What is wrong with the new version, from two looks some seconds apart. An empty list is a pass."""
    wrong = []
    for unit, what in (("sddm", "the login screen service"), ("nizhod", "the privacy service"),
                       ("firewalld", "the firewall")):
        if second.get(unit + ".ActiveState") != "active":
            wrong.append(f"{what} ({unit}) is {second.get(unit + '.ActiveState') or 'missing'}")
        elif first.get(unit + ".NRestarts") != second.get(unit + ".NRestarts"):
            wrong.append(f"{what} ({unit}) keeps restarting")
    if not greenboot_done(second):
        wrong.append("the check after each start (greenboot) did not finish")
    elif second.get("greenboot-healthcheck.Result") != "success" \
            or second.get("greenboot-healthcheck.ExecMainStatus") != "0":
        wrong.append("the check after each start (greenboot) failed")
    elif second.get("grub.greenboot_next_deployment_id"):
        wrong.append("greenboot still counts the new version as on trial")
    if second.get("nizhod.ActiveState") == "active":
        wrong += ["the privacy service does not have in place: " + what for what in privacy_missing(second)]
    # Nobody started it in the test: active means that it came up with the computer. A timer that is active but
    # has no next run is "elapsed".
    if second.get("timer.ActiveState") != "active" or second.get("timer.SubState") not in ("waiting", "running"):
        wrong.append("the timer that looks for updates is off")
    for name, what in DESKTOP.items():
        a, b = first.get("pid." + name), second.get("pid." + name)
        if not b:
            wrong.append(f"{what} ({second.get('name.' + name, name)}) is not running")
        elif a != b:
            wrong.append(f"{what} ({second.get('name.' + name, name)}) started again by itself")
    if second.get("new_account.dock") != "ribbon":
        wrong.append("a new account would not start with the Ribbon Dock (/etc/skel/.config/nizho/dock)")
    # name@something.service: the part after @ can differ at every start.
    known = {re.sub("@.*", "@", unit) for unit in old_failed}
    for unit in sorted(u for u in second["failed"] if re.sub("@.*", "@", u) not in known):
        wrong.append(f"{unit} failed, and did not in the version before")
    if second.get("signature_rule") != "yes":
        wrong.append("the rule that updates must be signed is gone")
    return wrong


def read_png(png):
    """(width, height, rows) of a picture as qmp.py writes it: three bytes a pixel, no filters."""
    data = Path(png).read_bytes()
    pos, size, packed = 8, None, b""
    while pos < len(data):
        length, kind = struct.unpack(">I4s", data[pos:pos + 8])
        body = data[pos + 8:pos + 8 + length]
        if kind == b"IHDR":
            size = struct.unpack(">II", body[:8])
        elif kind == b"IDAT":
            packed += body
        pos += 12 + length
    width, height = size
    raw, row = zlib.decompress(packed), width * 3 + 1
    return width, height, [raw[y * row + 1:(y + 1) * row] for y in range(height)]


def one_colour(png):
    """True when nearly the whole picture is one colour: a black or empty screen."""
    seen = collections.Counter()
    for line in read_png(png)[2][::4]:
        seen.update(line[x:x + 3] for x in range(0, len(line), 12))
    return seen.most_common(1)[0][1] > 0.99 * sum(seen.values())


def detail(png, box):
    """Percent of neighbouring pixels that differ clearly inside box (left, top, right, bottom; parts of the picture).
    Text and icons have such edges; a wallpaper, or a bar without content, hardly has any."""
    width, height, rows = read_png(png)
    left, right = round(box[0] * width), round(box[2] * width)
    count = sharp = 0
    for line in rows[round(box[1] * height):round(box[3] * height)]:
        grey = [line[x] + line[x + 1] + line[x + 2] for x in range(left * 3, right * 3, 3)]
        count += len(grey) - 1
        sharp += sum(abs(a - b) > 72 for a, b in zip(grey, grey[1:]))
    return 100 * sharp / count


def changed(before, after):
    """Percent of the picture that is clearly different."""
    a, b = b"".join(read_png(before)[2][::3]), b"".join(read_png(after)[2][::3])
    if len(a) != len(b):
        return 100
    return 100 * sum(abs(x - y) > 12 for x, y in zip(a[::7], b[::7])) / len(a[::7])


def images(status_text):
    """{'booted': digest, 'staged': digest, ...} from `bootc status --json`."""
    try:
        status = json.loads(status_text)["status"]
        return {slot: ((status.get(slot) or {}).get("image") or {}).get("imageDigest")
                for slot in ("booted", "staged", "rollback")}
    except (ValueError, KeyError, TypeError, AttributeError) as e:
        raise Failed("bootc status could not be read") from e


# ---- the machine --------------------------------------------------------------------------------

class Machine:
    """One qemu with the disk; commands go in over vsock, so the firewall and the closed SSH port stay as shipped."""

    def __init__(self, disk, code, variables, out):
        self.dir = Path(tempfile.mkdtemp(prefix="nizho-start-test."))
        self.disk, self.code, self.out, self.process, self.shots = disk, code, out, None, 0
        shutil.copy(variables, self.dir / "vars.qcow2")
        subprocess.run(["ssh-keygen", "-q", "-t", "ed25519", "-N", "", "-C", "start-test", "-f", self.dir / "key"],
                       check=True)

    def start(self):
        key = (self.dir / "key.pub").read_text().strip()
        # systemd in the machine writes this file from the firmware's data; the image itself stays unchanged.
        login = base64.b64encode(("d /root/.ssh 0700 root root -\n"
                                  f"f+ /root/.ssh/authorized_keys 0600 root root - {key}\n").encode()).decode()
        self.process = subprocess.Popen(
            ["qemu-system-x86_64", "-enable-kvm", "-m", "6144", "-cpu", "host", "-smp", "4",
             "-machine", "q35,smm=on", "-global", "driver=cfi.pflash01,property=secure,value=on",
             "-drive", f"if=pflash,format=qcow2,readonly=on,file={self.code}",
             "-drive", f"if=pflash,format=qcow2,file={self.dir}/vars.qcow2",
             "-drive", f"file={self.disk},format=raw,if=none,id=hd0,cache=unsafe,discard=unmap",
             "-device", "virtio-blk-pci,drive=hd0,bootindex=1",
             "-device", "virtio-vga,xres=1440,yres=900", "-display", "none", "-usb", "-device", "usb-tablet",
             "-device", "vhost-vsock-pci,guest-cid=42",
             "-smbios", f"type=11,value=io.systemd.credential.binary:tmpfiles.extra={login}",
             "-netdev", "user,id=n0", "-device", "virtio-net-pci,netdev=n0",
             "-qmp", f"unix:{self.dir}/qmp,server,nowait", "-serial", f"file:{self.out}/serial.log"],
            stdin=subprocess.DEVNULL, stdout=open(self.out / "qemu.log", "ab"), stderr=subprocess.STDOUT)

    def run(self, command, data="", limit=60):
        """(exit status, output, errors). 255 means the machine did not answer."""
        argv = ["ssh", "-q", "-i", str(self.dir / "key"), "-o", "StrictHostKeyChecking=no",
                "-o", "UserKnownHostsFile=/dev/null", "-o", "ConnectTimeout=5", "-o", "ServerAliveInterval=10",
                "-o", "BatchMode=yes", "-o", "ProxyCommand=socat - VSOCK-CONNECT:42:22", "root@vm", command]
        try:
            done = subprocess.run(argv, input=data.encode(), capture_output=True, timeout=limit)
        except subprocess.TimeoutExpired:
            return 255, "", f"no answer within {limit} s"
        return done.returncode, done.stdout.decode(errors="replace"), done.stderr.decode(errors="replace")

    def qmp(self, *words):
        try:
            return subprocess.run([sys.executable, "-I", QMP, self.dir / "qmp", *words], capture_output=True,
                                  timeout=90).returncode == 0
        except subprocess.TimeoutExpired:
            return False

    def shot(self, name):
        self.shots += 1
        path = self.out / f"{self.shots:02d}-{name}.png"
        return path if self.qmp("shot", str(path)) and path.exists() else None

    def type(self, text):
        self.qmp("type", text)

    def key(self, name):
        self.qmp("key", name)

    def stop(self):
        if self.process and self.process.poll() is None:
            self.run("systemctl poweroff", limit=20)
            try:
                self.process.wait(60)
            except subprocess.TimeoutExpired:
                self.process.kill()
                self.process.wait()
        shutil.rmtree(self.dir, ignore_errors=True)


# ---- the test -----------------------------------------------------------------------------------

class Test:
    def __init__(self, machine, out, image, tag, digest, old_digest, following, test_key=None, clock=time.monotonic,
                 sleep=time.sleep):
        self.m, self.out, self.image, self.tag, self.following = machine, out, image, tag, following
        self.new, self.old, self.test_key = digest, old_digest, test_key
        self.clock, self.sleep = clock, sleep
        self.lines, self.boot_id, self.booted, self.old_rule, self.login_empty = [], None, None, False, False
        # Small letters only: every keyboard layout types them the same way in the test.
        self.password = "".join(secrets.choice("abcdefghjkmnpqrstuvwxyz") for _ in range(14))
        self.facts_script = (HERE / "guest-facts.sh").read_text()

    def say(self, line):
        self.lines.append(line)
        print(f"[{int(self.clock()) // 60:4d} min] {line}", flush=True)

    def until(self, check, minutes, pause=5):
        """Ask again and again. The last answer, which is false when time ran out."""
        end = self.clock() + minutes * MINUTE
        while True:
            answer = check()
            if answer or self.clock() >= end:
                return answer
            self.sleep(pause)

    def must(self, command, what, data="", limit=60):
        status, text, errors = self.m.run(command, data, limit)
        if status != 0:
            raise Failed(f"{what} (exit {status}): {' '.join((errors or text).split())[-300:]}")
        return text

    def facts(self):
        """What runs now; {} while the machine does not answer."""
        status, text, _ = self.m.run(f"bash -s {USER}", self.facts_script, 60)
        return parse_facts(text) if status == 0 else {}

    def came_up(self, minutes=10):
        """Wait for a start other than the last one."""
        def answered():
            status, text, _ = self.m.run("cat /proc/sys/kernel/random/boot_id", limit=20)
            return text.strip() if status == 0 and text.strip() not in ("", self.boot_id) else None
        found = self.until(answered, minutes)
        if not found:
            self.m.shot("no-answer")
            raise Failed(f"the computer did not come up within {minutes} minutes")
        self.boot_id = found

    def restart(self):
        self.m.run("systemctl reboot", limit=30)
        self.came_up()

    def status(self):
        # Right after a start bootc can be busy for a moment.
        text = self.until(lambda: self.m.run("bootc status --json", limit=60)[1].strip(), 2)
        return images(text)

    def sign_in(self, name):
        """Type the password at the login screen, as a person does. True when the desktop's programs run."""
        self.login_empty = False
        greeter = self.until(lambda: (self.facts() or {}).get("greeter"), 4)
        if not greeter:
            self.m.shot(name + "-no-login-screen")
            return False
        self.sleep(15)
        self.login_empty = True
        for _ in range(3):
            shot = self.m.shot(name + "-login")
            self.login_empty = self.login_empty and bool(shot) and one_colour(shot)
            # Shift wakes a dimmed screen and leaves the clock; it writes nothing into the password.
            self.m.key("shift")
            self.sleep(2)
            self.m.type(self.password)
            if self.until(lambda: (self.facts() or {}).get("pid.kwin_wayland"), 2):
                break
        else:
            self.m.shot(name + "-login-failed")
            return False
        done = self.until(lambda: (lambda f: f and not desktop_missing(f))(self.facts()), 4)
        self.sleep(20)
        return bool(done)

    def old_version(self):
        self.m.start()
        self.came_up()
        booted = self.status()["booted"]
        if booted != self.old:
            raise Failed(f"the disk runs {booted}, not the version it was made from")
        self.must(f"/usr/libexec/nizho-oobe-apply {USER} 0 dark", "the account could not be made", self.password + "\n",
                  180)
        self.must(f"echo kept > {KEPT} && chown {USER} {KEPT}", "a file could not be written")
        self.restart()
        good = self.sign_in("old")
        self.until(lambda: greenboot_done(self.facts()), 5)
        facts = self.facts()
        self.m.shot("old-desktop")
        if not good:
            self.say("NOTE: the version people have now did not reach the desktop here")
        for unit in sorted(facts.get("failed", ())):
            self.say(f"NOTE: {unit} failed in the version people have now")
        self.old_rule = facts.get("signature_rule") == "yes"
        self.say("PASS: the version people have now is installed, with an account")
        return good, facts.get("failed", set())

    def trust(self, name, key):
        """The machine accepts this key for this one tag; the rule for the repository stays as shipped."""
        rule = [{"type": "sigstoreSigned", "keyPath": f"/etc/pki/containers/{name}.pub",
                 "signedIdentity": {"type": "matchRepository"}}]
        self.must(f"cat > /etc/pki/containers/{name}.pub", "a test key could not be written", key)
        self.must("python3 -I -c 'import json, sys; p = \"/etc/containers/policy.json\"; c = json.load(open(p)); "
                  "n = json.load(sys.stdin); c[\"transports\"][\"docker\"].update(n); "
                  "json.dump(c, open(p, \"w\"), indent=4)'", "a test key could not be added",
                  json.dumps({f"{self.image}:{self.tag}": rule}))

    def switch(self):
        ref = f"{self.image}:{self.tag}"
        if self.test_key:
            status, text, errors = self.m.run(f"bootc switch {ref}", limit=5 * MINUTE)
            if status == 0:
                raise Failed("an image signed with the test key was accepted without that key")
            if "signature" not in (text + errors).lower():
                raise Failed("the switch was refused, but not because of the signature: "
                             + " ".join((errors or text).split())[-300:])
            self.say("PASS: refused while the computer does not know the test key")
            self.trust("start-test", self.test_key)
        for attempt in range(3):
            status, text, errors = self.m.run(f"bootc switch {ref}", limit=25 * MINUTE)
            if status == 0 or status == 255:
                break
            self.sleep(30)
        if status != 0:
            raise Failed("the computer did not accept the new version: " + " ".join((errors or text).split())[-400:])
        if self.status()["staged"] != self.new:
            raise Failed("another image than the one built in this run is waiting for the restart")
        if self.test_key:
            self.say("PASS: downloaded and accepted with the test key")
        elif self.old_rule:
            self.say("PASS: downloaded and accepted by the computer's own signature rule")
        else:
            self.say("NOTE: downloaded, but the version people have now does not ask for a signature")

    def look(self):
        """What a person would miss on the desktop, as a list. The launcher is opened with the Meta key."""
        desktop = self.m.shot("new-desktop")
        if not desktop:
            return ["no picture of the screen could be taken"]
        if one_colour(desktop):
            return ["the screen is empty although the desktop runs"]
        wrong = [f"{what} is not to be seen on the screen" for what, place in (("the top bar", BAR), ("the dock", DOCK))
                 if detail(desktop, place) < DRAWN]
        self.m.key("meta_l")
        for _ in range(3):
            self.sleep(5)
            launcher = self.m.shot("new-launcher")
            if launcher and changed(desktop, launcher) >= OPENED:
                break
        else:
            wrong.append("the launcher does not open with the Meta key")
        self.m.key("esc")
        return wrong

    def new_version(self, old_failed):
        self.restart()
        self.booted = self.status()["booted"]
        if self.booted != self.new:
            raise Failed("the new version did not start; the computer is on the version before it")
        started = self.boot_id
        signed_in = self.sign_in("new")
        self.until(lambda: greenboot_done(self.facts()), 6)
        # nizhod looks at its settings once a minute.
        self.until(lambda: not privacy_missing(self.facts()), 3)
        first = self.facts()
        # Between the two looks: a program that ends when the launcher opens is noticed, too.
        seen = self.look()
        self.sleep(30)
        second = self.facts()
        if not first or not second or second.get("boot_id") != started:
            raise Failed("the new version restarted by itself or stopped answering")
        wrong = judge(first, second, old_failed)
        if not signed_in and not desktop_missing(second):
            wrong.append("signing in took too long")
        elif not signed_in:
            wrong.append("signing in at the login screen did not reach the desktop")
        if self.login_empty:
            wrong.append("the login screen is empty")
        wrong += seen
        for site in SITES:
            if self.until(lambda s=site: self.m.run(f"getent hosts {s}", limit=20)[0] == 0, 1):
                break
        else:
            wrong.append("no website name could be looked up")
        if not self.until(lambda: self.m.run(CHECK, limit=2 * MINUTE)[0] == 0, 3, 20):
            wrong.append("the check for updates does not work")
        if self.m.run(f"grep -qx kept {KEPT}")[0] != 0:
            wrong.append("a file in the user's folder is gone")
        if wrong:
            raise Failed("; ".join(wrong))
        self.say("PASS: the new version starts, signs in, and the desktop, dock, privacy service and firewall run")
        self.say("PASS: the bar and the dock are drawn, and the launcher opens")
        self.say("PASS: website names are found and the check for updates works")

    def run_updater(self):
        """Start the update service as its timer does. (None or what went wrong, its log). The stamp of an earlier run
        stays, as on a real computer; only a newer one counts."""
        status, text, _ = self.m.run(
            f"since=$(date +%s); systemctl start {UPDATER}.service; echo start=$?; "
            f"systemctl show {UPDATER}.service -p Result; [ \"$(cat {STAMP})\" -ge $since ] && echo stamp=yes; echo ---; "
            f"journalctl -u {UPDATER}.service --since @$since -o cat --no-pager -n 60", limit=25 * MINUTE)
        facts, _, log = text.partition("---\n")
        facts = parse_facts(facts)
        if status == 255 or "start" not in facts:
            return "the computer stopped answering", log
        if facts["start"] != "0" or facts.get("Result") not in ("success", "exec-condition"):
            return f"it failed ({facts.get('Result')})", log
        if facts.get("stamp") != "yes":
            return "it was skipped", log
        return None, log

    def next_update(self):
        """The new version finds, downloads and starts the version after it, and only with a signature it knows."""
        def tail(log):
            return " ".join(log.split())[-300:]

        self.must("bootc rollback", "returning to the new version could not be prepared", limit=3 * MINUTE)
        self.restart()
        if self.status()["booted"] != self.new:
            raise Failed("the new version did not start a second time")
        self.until(lambda: greenboot_done(self.facts()), 6)
        for _ in range(3):  # the real registry, over the real network
            wrong, log = self.run_updater()
            if not wrong:
                break
            self.sleep(30)
        if wrong:
            raise Failed(f"the update service does not work, {wrong}: {tail(log)}")
        self.say("PASS: the timer that looks for updates is on, and the update service it starts works")
        for path, content in self.following.offer().items():
            self.must(f"mkdir -p {Path(path).parent} && cat > {path}", "the next version could not be offered", content)
        wrong, log = self.run_updater()
        if not wrong or self.status()["staged"]:
            raise Failed("the new version accepts an update signed with a key it does not know")
        if "signature" not in log.lower():
            raise Failed(f"the next version was refused, but not because of the signature, {wrong}: {tail(log)}")
        self.say("PASS: the update service refuses a next version signed with a key it does not know")
        self.trust("start-test-next", self.following.key)
        status, text, errors = self.m.run(CHECK, limit=5 * MINUTE)
        if status != 0 or self.following.digest not in text:
            raise Failed(f"the check for updates does not find the next version (exit {status}): {tail(text + errors)}")
        wrong, log = self.run_updater()
        if wrong:
            raise Failed(f"the update service did not download the next version, {wrong}: {tail(log)}")
        if self.status()["staged"] != self.following.digest:
            raise Failed("the update service ran, but the next version is not waiting for the restart")
        self.say("PASS: with that key known, the check finds the next version and the update service downloads it")
        # The last step of an update is done while the computer shuts down, by the version that is running.
        self.restart()
        if self.status()["booted"] != self.following.digest:
            raise Failed("the next version was downloaded, but the computer did not start it; look at the shutdown "
                         "of the start before this one")
        self.until(lambda: greenboot_done(self.facts()), 6)
        if self.facts().get("boot_id") != self.boot_id:
            raise Failed("the next version restarted by itself or stopped answering")
        if self.m.run(f"test -f /{next_version.MARKER} && grep -qx kept {KEPT}")[0] != 0:
            raise Failed("the next version runs, but not all of its files or the user's are there")
        self.say("PASS: after a restart the computer runs that next version")

    def go_back(self, old_was_good):
        self.must("bootc rollback", "going back could not be prepared", limit=3 * MINUTE)
        self.restart()
        if self.status()["booted"] != self.old:
            raise Failed("after going back, the version before is not running")
        if self.m.run(f"grep -qx kept {KEPT}")[0] != 0:
            raise Failed("after going back, a file in the user's folder is gone")
        if old_was_good and not self.sign_in("back"):
            raise Failed("after going back, signing in does not reach the desktop")
        self.m.shot("back-desktop")
        self.say("PASS: going back brings the version before, and the user's file is still there")

    def logs(self, name):
        """What the test machine wrote, for finding the reason of a failure."""
        status, text, _ = self.m.run(
            "bootc status; echo; systemctl --failed --no-pager; echo; rpm -q kernel bootc kwin plasma-workspace sddm; "
            "echo; grub2-editenv list; echo; journalctl --list-boots --no-pager; echo; "
            "journalctl -b -p warning --no-pager -n 400; echo; "
            "echo '--- the start before this one'; journalctl -b -1 --no-pager -n 100 -u 'ostree-finalize*'; journalctl -b -1 -p warning --no-pager -n 400; echo; "
            "journalctl -b --no-pager -n 300 -u sddm -u nizhod -u 'greenboot*' -u 'bootc*'; echo; "
            f"journalctl -b --no-pager -n 300 _UID=$(id -u {USER} 2>/dev/null || echo 0)", limit=90)
        (self.out / f"{name}.txt").write_text(text if text else f"no answer ({status})\n")

    def go(self):
        passed, stage = False, "old version"
        try:
            old_was_good, old_failed = self.old_version()
            stage = "update"
            self.switch()
            stage = "new version"
            self.new_version(old_failed)
            self.logs("new-version")
            stage = "going back"
            self.go_back(old_was_good)
            stage = "the update after this one"
            self.next_update()
            passed = True
        except Failed as e:
            self.say(f"FAIL ({stage}): {e}")
            self.m.shot("fail")
            self.logs("fail")
        finally:
            self.finish(passed)
        return passed

    def finish(self, passed):
        head = "### Start test: " + ("passed" if passed else "NOT PASSED, this image is not published")
        (self.out / "summary.md").write_text("\n".join(
            [head, "", f"New `{self.new}`", "", f"Before `{self.old}`", ""] + ["- " + line for line in self.lines]
            + ["", "A virtual machine only: it says nothing about graphics cards, Wi-Fi, sound or sleep."]) + "\n")
        for path in self.out.glob("*"):
            if path.suffix in (".txt", ".md", ".log") and self.password in path.read_text(errors="replace"):
                path.write_text(path.read_text(errors="replace").replace(self.password, "PASSWORD"))
        # Last: without this file there is no result.
        (self.out / "result.json").write_text(json.dumps({"passed": passed, "digest": self.booted}) + "\n")


def main():
    parser = argparse.ArgumentParser()
    for name in ("disk", "image", "tag", "digest", "old-digest", "ovmf-code", "ovmf-vars", "out"):
        parser.add_argument("--" + name, required=True)
    parser.add_argument("--test-key")
    a = parser.parse_args()
    for value in (a.digest, a.old_digest):
        if not re.fullmatch(r"sha256:[0-9a-f]{64}", value):
            parser.error("not a digest")
    if not re.fullmatch(r"[a-z0-9./-]+", a.image) or not re.fullmatch(r"[A-Za-z0-9_][A-Za-z0-9_.-]{0,127}", a.tag):
        parser.error("not an image name and tag")
    if a.digest == a.old_digest:
        parser.error("the new version is the one people have already")
    out = Path(a.out)
    out.mkdir(parents=True, exist_ok=True)
    following = next_version.fetch(a.image, a.tag, a.digest)
    following.start()
    machine = Machine(a.disk, a.ovmf_code, a.ovmf_vars, out)
    try:
        test = Test(machine, out, a.image, a.tag, a.digest, a.old_digest, following,
                    Path(a.test_key).read_text() if a.test_key else None)
        return 0 if test.go() else 1
    finally:
        machine.stop()
        following.stop()


if __name__ == "__main__":
    sys.exit(main())
