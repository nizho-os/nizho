#!/usr/bin/env python3
"""Crest in a real, hidden KWin session: memory, first frame, turning round, screen choice, edges.

The QML tests check the maths. This script starts a KWin of its own (virtual outputs, nothing on
any real screen) and drives a Crest built with -DCREST_TEST_HOOKS=ON through its test bus name:

  cmake -S desktop/nizho-crest -B BUILD -DCREST_TEST_HOOKS=ON \
        -DCREST_MENU_DIR=$PWD/desktop/plasma-quicksettings/contents/ui && cmake --build BUILD
  scripts/test-crest-live.py BUILD/nizho-crest [--brand arka] [-- arguments for Crest]

A stand-in player (crest-fake-player.py, needs PyGObject) checks the media tab: it comes and goes
with the music, survives a player that vanishes or floods (titles, and large cover pictures: one
is read a second, memory stays under the service's MemoryMax), names nothing while stand-in privacy
dots report a screen recording, have no reading, or are not there at all, takes no cover from a network folder's place, costs no processor
time while nothing moves, hides in meeting mode and sits below a bar of 36 or 48 px.

It needs kwin_wayland, dbus-daemon and gdbus; the edge check also needs kscreen-doctor and
spectacle. Without them it prints SKIP and leaves with 0 (the CI container has no KWin).

It never touches the real session: HOME and XDG_RUNTIME_DIR are new temporary directories (0700),
the bus is a new dbus-daemon on unix:tmpdir=/tmp, the environment is built from nothing, and only
the processes it started are stopped. It refuses to run if its bus address is under /run/user.

OpenGL is forced to Mesa's llvmpipe, the driver of a virtual machine, so the limits are the ones of
the VM checkpoint: after the first opening at most 70 MiB, no steady growth over 501 openings (that
part takes 13 to 18 minutes), first frame within 25 ms, a second press of the shortcut turns the motion
round within 30 ms, the panel opens on KWin's active output, and the outline is one device pixel
wide at 100, 125, 150 and 250 %.
Numbers from this script are host numbers, not numbers of the image.
"""
import json
import os
import shutil
import signal
import struct
import subprocess
import sys
import tempfile
import threading
import time
import zlib

BRAND = "nizho"
BUS = {"nizho": "org.nizho.Crest", "arka": "org.arka.Crest"}
MESA = "/usr/share/glvnd/egl_vendor.d/50_mesa.json"
REFRESH_MS = 1000 / 60

BUS_CONFIG = """<busconfig>
  <type>session</type>
  <listen>unix:tmpdir=/tmp</listen>
  <auth>EXTERNAL</auth>
  <policy context="default">
    <allow send_destination="*" eavesdrop="true"/>
    <allow eavesdrop="true"/>
    <allow own="*"/>
  </policy>
</busconfig>
"""

fails = []


def check(ok, text):
    print(("ok    " if ok else "FAIL  ") + text)
    if not ok:
        fails.append(text)


class Session:
    """One hidden KWin with its own bus, home and runtime directory."""

    def __init__(self, outputs, prepare=None):
        """prepare(self) runs with the bus and the home there, before KWin starts."""
        self.procs = []
        self.home = tempfile.mkdtemp(prefix="crest-test-home.")
        self.rt = tempfile.mkdtemp(prefix="crest-test-rt.")
        os.chmod(self.rt, 0o700)
        self.sock = "crest-test-%d" % os.getpid()
        self.env = {
            "PATH": os.environ.get("PATH", "/usr/bin:/bin"), "LANG": "C.UTF-8", "HOME": self.home,
            "XDG_RUNTIME_DIR": self.rt, "XDG_CONFIG_HOME": self.home + "/.config",
            "XDG_DATA_HOME": self.home + "/.local/share", "XDG_CACHE_HOME": self.home + "/.cache",
            "XDG_STATE_HOME": self.home + "/.local/state", "QT_NO_XDG_DESKTOP_PORTAL": "1",
        }
        for d in ("XDG_CONFIG_HOME", "XDG_DATA_HOME", "XDG_CACHE_HOME", "XDG_STATE_HOME"):
            os.makedirs(self.env[d], exist_ok=True)
        # a bus of its own, with no service directories: nothing of the machine's can be started on it
        conf = os.path.join(self.home, "bus.conf")
        with open(conf, "w") as f:
            f.write(BUS_CONFIG)
        bus = subprocess.Popen(["dbus-daemon", "--config-file=" + conf, "--nofork", "--print-address=1"],
                               env=self.env, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL, text=True)
        self.procs.append(bus)
        addr = bus.stdout.readline().strip()
        if not (addr.startswith("unix:path=/tmp/") or addr.startswith("unix:abstract=/tmp/")) or "/run/user/" in addr:
            self.close()
            raise RuntimeError("refusing: the test bus is not under /tmp: %r" % addr)
        self.env["DBUS_SESSION_BUS_ADDRESS"] = addr
        # the computer's own network and Bluetooth services are never asked or told anything
        self.env["DBUS_SYSTEM_BUS_ADDRESS"] = addr
        if prepare:
            prepare(self)
        self.kwin_log = open(os.path.join(self.home, "kwin.log"), "w")
        self.procs.append(subprocess.Popen(
            ["kwin_wayland", "--virtual", "-s", self.sock, "--width", "1920", "--height", "1080",
             "--output-count", str(outputs), "--no-lockscreen"],
            # this KWin shows nothing of the user's: let the screenshot and input tools in without a desktop file
            env=dict(self.env, KWIN_SCREENSHOT_NO_PERMISSION_CHECKS="1", KWIN_WAYLAND_NO_PERMISSION_CHECKS="1"), stdout=self.kwin_log, stderr=self.kwin_log))
        for _ in range(80):
            if os.path.exists(os.path.join(self.rt, self.sock)):
                break
            time.sleep(0.25)
        else:
            self.close()
            raise RuntimeError("kwin_wayland did not start")
        self.env["WAYLAND_DISPLAY"] = self.sock
        self.env["QT_QPA_PLATFORM"] = "wayland"
        time.sleep(1)
        self.crest = None
        self.log = None
        self.seen = [None, 0, []]   # the log, how far it was read, its events

    def gdbus(self, dest, path, method, *args):
        cmd = ["gdbus", "call", "--session", "--dest", dest, "--object-path", path, "--method", method, *args]
        r = subprocess.run(cmd, env=self.env, capture_output=True, text=True, timeout=10)
        return r.stdout.strip()

    def test(self, method, *args):
        return self.gdbus(BUS[BRAND], "/CrestTest", BUS[BRAND] + "Test." + method, *args)

    def active_output(self):
        out = self.gdbus("org.kde.KWin", "/KWin", "org.kde.KWin.activeOutputName")
        return out.strip("(),'\" ")

    def switch_to_screen(self, n):
        self.gdbus("org.kde.kglobalaccel", "/component/kwin", "org.kde.kglobalaccel.Component.invokeShortcut", "Switch to Screen %d" % n)
        time.sleep(0.4)

    def start_crest(self, binary, *args):
        self.stop_crest()
        env = dict(self.env, LIBGL_ALWAYS_SOFTWARE="1")
        if os.path.exists(MESA):
            env["__EGL_VENDOR_LIBRARY_FILENAMES"] = MESA
        self.log = os.path.join(self.home, "crest-%d.log" % time.monotonic_ns())
        self.crest = subprocess.Popen([binary, "--test-hooks", "--trace", "--idle", "hidden", *args], env=env,
                                      stdout=subprocess.DEVNULL, stderr=open(self.log, "w"))
        self.procs.append(self.crest)
        self.wait(lambda e: e["ev"] == "start", 10)
        for _ in range(40):   # the test bus name is there a moment after the start line
            if "Toggle" in self.gdbus(BUS[BRAND], "/CrestTest", "org.freedesktop.DBus.Introspectable.Introspect"):
                break
            time.sleep(0.25)

    def stop_crest(self):
        if self.crest and self.crest.poll() is None:
            self.crest.terminate()
            self.crest.wait(timeout=5)
        self.crest = None

    def events(self):
        """All events of this Crest. Only the new lines are read: the log is long after 500 openings."""
        if self.seen[0] != self.log:
            self.seen = [self.log, 0, []]
        with open(self.log, "rb") as f:
            f.seek(self.seen[1])
            for line in f:
                if not line.endswith(b"\n"):   # still being written
                    break
                self.seen[1] += len(line)
                i = line.find(b"J {")
                if i >= 0:
                    try:
                        self.seen[2].append(json.loads(line[i + 2:].decode(errors="replace")))
                    except ValueError:
                        pass
        return list(self.seen[2])

    def wait(self, pred, timeout, since=0):
        end = time.monotonic() + timeout
        while time.monotonic() < end:
            hit = [e for e in self.events()[since:] if pred(e)]
            if hit:
                return hit[0]
            time.sleep(0.05)
        return None

    def toggle_and_settle(self):
        """One press; waits until the motion it started has settled."""
        n = len(self.events())
        self.test("Toggle")
        return self.wait(lambda e: e["ev"] == "frames" and e["reason"] == "settled", 5, n)

    def panel_open(self):
        last = [e for e in self.events() if e["ev"] == "begin" and e["label"] in ("open", "close")]
        return bool(last) and last[-1]["label"] == "open"

    def set_panel(self, want):
        if self.panel_open() != want:
            self.toggle_and_settle()

    def memory(self):
        """(PSS, private anonymous) in MiB."""
        pss = anon = 0
        with open("/proc/%d/smaps_rollup" % self.crest.pid) as f:
            for line in f:
                k, _, v = line.partition(":")
                if k == "Pss":
                    pss = int(v.split()[0])
                elif k == "Pss_Anon":
                    anon = int(v.split()[0])
        return pss / 1024, anon / 1024

    def close(self):
        for p in reversed(self.procs):
            if p.poll() is None:
                p.terminate()
                try:
                    p.wait(timeout=5)
                except subprocess.TimeoutExpired:
                    p.kill()
        # what the bus or a panel started in this session and nobody waits for (a calendar's agents, for one)
        for pid in filter(str.isdigit, os.listdir("/proc")):
            try:
                with open("/proc/%s/environ" % pid, "rb") as f:
                    if ("HOME=" + self.home).encode() in f.read().split(b"\0"):
                        os.kill(int(pid), signal.SIGTERM)
            except OSError:
                pass
        for d in (self.home, self.rt):
            shutil.rmtree(d, ignore_errors=True)


# services that this session does not have, and the radio switch that a computer without radios (or a closed box)
# does not have: Plasma's own readers say so, and Home leaves those controls out
NOT_HERE = ("org.kde.ScreenBrightness", "org.freedesktop.UPower", "/dev/rfkill")
FAKE = os.path.join(os.path.dirname(os.path.abspath(__file__)), "crest-fake-player.py")
# a stand-in top bar: a layer surface that reserves its height, as the Plasma panel does
BAR = """import QtQuick
import QtQuick.Window
import org.kde.layershell as LayerShell
Window {
    visible: true; width: 600; height: %d; color: "#203040"
    LayerShell.Window.anchors: LayerShell.Window.AnchorTop | LayerShell.Window.AnchorLeft | LayerShell.Window.AnchorRight
    LayerShell.Window.exclusionZone: %d
}
"""


def player(s, name, **state):
    p = subprocess.Popen([sys.executable, FAKE, name, json.dumps(state)], env=s.env, stdin=subprocess.PIPE,
                         stdout=subprocess.PIPE, text=True)
    s.procs.append(p)
    if p.stdout.readline().strip() != "ready":
        raise RuntimeError("the stand-in player did not start")
    return p


def send(p, **command):
    p.stdin.write(json.dumps(command) + "\n")
    p.stdin.flush()


def write_png(path, w, h, rgb):
    """A plain PNG of one colour: small as a file, full size when it is decoded."""
    raw = (b"\0" + bytes(rgb) * w) * h

    def chunk(kind, body):
        return struct.pack(">I", len(body)) + kind + body + struct.pack(">I", zlib.crc32(kind + body))
    with open(path, "wb") as f:
        f.write(b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", struct.pack(">IIBBBBB", w, h, 8, 2, 0, 0, 0))
                + chunk(b"IDAT", zlib.compress(raw, 1)) + chunk(b"IEND", b""))


def peak_mib(pid):
    """The most memory the process has held at once (VmHWM)."""
    with open("/proc/%d/status" % pid) as f:
        for line in f:
            if line.startswith("VmHWM:"):
                return int(line.split()[1]) / 1024
    return 0


def kib(path, keys):
    with open(path) as f:
        return {k: int(v.split()[0]) for k, _, v in (line.partition(":") for line in f) if k in keys}


class Held:
    """What a process holds, looked at every 20 ms: the most Pss, and the most RssAnon + RssShmem, in MiB."""

    def __init__(self, pid):
        self.pid, self.pss, self.own, self.go = pid, 0.0, 0.0, True
        self.thread = threading.Thread(target=self.watch, daemon=True)
        self.thread.start()

    def watch(self):
        while self.go:
            try:
                self.pss = max(self.pss, kib("/proc/%d/smaps_rollup" % self.pid, ("Pss",)).get("Pss", 0) / 1024)
                self.own = max(self.own, sum(kib("/proc/%d/status" % self.pid, ("RssAnon", "RssShmem")).values()) / 1024)
            except OSError:
                pass
            time.sleep(0.02)

    def stop(self):
        self.go = False
        self.thread.join(1)
        return self.pss, self.own


def libraries(pid):
    try:
        with open("/proc/%s/maps" % pid) as f:
            return {line.split(None, 5)[5].strip() for line in f if ".so" in line and line.count(" ") >= 5}
    except OSError:
        return set()


def libraries_shared(pid):
    """Does another process map the libraries this one has loaded? Counted by file size; a tenth may be its own."""
    mine, others = libraries(pid), set()
    for other in os.listdir("/proc"):
        if other.isdigit() and int(other) != pid:
            others |= libraries(other) & mine

    def size(paths):
        return sum(os.path.getsize(p) for p in paths if os.path.isfile(p))
    return bool(mine) and size(mine - others) <= 0.1 * size(mine)


def memory_max_mib():
    """MemoryMax= of the service, the limit the cover flood must stay under."""
    unit = os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "system", "systemd", "%s-crest.service" % BRAND)
    with open(unit) as f:
        for line in f:
            if line.startswith("MemoryMax=") and line.strip().endswith("M"):
                return int(line.strip()[len("MemoryMax="):-1])
    return None


def last_media(s):
    return [e for e in s.events() if e["ev"] == "media"][-1]


def cpu_ms(pid):
    with open("/proc/%d/stat" % pid) as f:
        fields = f.read().rsplit(")", 1)[1].split()
    return (int(fields[11]) + int(fields[12])) * 1000 / os.sysconf("SC_CLK_TCK")


def read_bytes(pid):
    """What the process has read so far, files included."""
    with open("/proc/%d/io" % pid) as f:
        return int(f.read().split("rchar:")[1].split()[0])


def tab_shown(s):
    last = [e for e in s.events() if e["ev"] == "visible"]
    return bool(last) and last[-1]["v"]


def media_checks(binary, extra):
    s = Session(1)
    try:
        s.env["CREST_LINGER_MS"] = "2500"
        s.start_crest(binary, *extra)
        art = s.home + "/art.png"   # not a place a player may use
        time.sleep(3)               # it reads its pages ahead one second after the start
        start = cpu_ms(s.crest.pid)
        time.sleep(3)
        check(not tab_shown(s) and cpu_ms(s.crest.pid) - start <= 10, "nothing plays: no window, %.0f ms of processor time in 3 s" % (cpu_ms(s.crest.pid) - start))

        # no privacy dots yet (as right after sign-in, or with their switch off): nothing is named
        p = player(s, "one", art="file:///etc/hostname")
        time.sleep(1.5)
        last = last_media(s)
        check(tab_shown(s) and last["live"], "a player starts: the tab is there")
        seen = [e for e in s.events() if e["ev"] == "media"]
        check(not [e for e in seen if not e.get("hidden") or e["titleChars"] or e["artistChars"] or e["art"] or e["icon"] or e.get("names")]
              and last.get("why") == "off" and not [e for e in s.events() if e["ev"] == "art"],
              "no privacy dots: no title, artist, cover, icon or player name at any moment, and no picture is read")
        dots = player(s, "dots", status="Stopped")
        n = len(s.events())
        send(dots, captures="[]", brand=BRAND)
        got = s.wait(lambda e: e["ev"] == "media" and e.get("hidden") is False, 5, n)
        check(bool(got) and got["titleChars"] == len("La mer") and got["names"] == 1, "the dots start and report no screen capture: the title is shown")
        s.wait(lambda e: e["ev"] == "art", 5, n)
        reads = [e for e in s.events() if e["ev"] == "art"]
        check(len(reads) == 1 and not reads[0]["shown"], "a picture outside the allowed places is not shown (%d read(s))" % len(reads))
        for url in ("http://example.invalid/a.png", "file://otherhost/tmp/a.png"):
            send(p, set={"art": url})
            time.sleep(0.4)
        check(not last_media(s)["art"] and len([e for e in s.events() if e["ev"] == "art"]) == 1,
              "a network or other-host address is dropped from its text alone: nothing is read")
        # places a player may not use: a missing file, a pipe, an SVG, and where network folders, GVfs
        # and the document portal are mounted below the runtime folder
        fifo = s.rt + "/pipe.png"
        os.mkfifo(fifo)
        svg = s.rt + "/a.svg"
        with open(svg, "w") as f:
            f.write('<svg xmlns="http://www.w3.org/2000/svg" width="9" height="9"/>')
        refused = ["file://" + art, "file://" + fifo, "file://" + svg]
        for sub in ("kio-fuse-AbCdEf/smb/server/share", "gvfs/smb-share", "doc/by-app/org.example.Player"):
            os.makedirs(os.path.join(s.rt, sub))
            write_png(os.path.join(s.rt, sub, "cover.png"), 64, 64, (10, 120, 200))
            refused.append("file://" + os.path.join(s.rt, sub, "cover.png"))
        n = len(s.events())
        for url in refused:
            send(p, set={"art": url})
            time.sleep(1.3)
        reads = [e for e in s.events()[n:] if e["ev"] == "art"]
        check(len(reads) == len(refused) and not [e for e in reads if e["shown"]],
              "missing file, pipe, SVG, network-folder, GVfs and portal places: %d read(s), %d shown" % (len(reads), len([e for e in reads if e["shown"]])))

        # the screen is recorded or shared (the privacy dots say so): nothing is named on any screen
        cover = s.rt + "/cover.png"
        write_png(cover, 600, 600, (200, 60, 40))
        n = len(s.events())
        send(p, set={"title": "Secret title", "artist": "Secret artist", "art": "file://" + cover})
        got = s.wait(lambda e: e["ev"] == "art", 5, n)
        last = last_media(s)
        check(bool(got) and got["shown"] and last["titleChars"] == 12 and last["artistChars"] == 13 and last["art"],
              "nothing is shared: title, artist and a cover from the runtime folder are shown")
        screen = '[{"kind":"microphone","name":"Call","source":"program","path":null,"app_id":null,"since":0},' \
                 '{"kind":"screen","name":"Recorder","source":"portal","path":null,"app_id":null,"since":0}]'
        n = len(s.events())
        send(dots, captures=screen, brand=BRAND)
        got = s.wait(lambda e: e["ev"] == "media" and e.get("hidden"), 5, n)
        check(bool(got) and got["why"] == "shared" and got["titleChars"] == 0 and got["artistChars"] == 0 and not got["art"]
              and not got["icon"] and got["names"] == 0,
              "the dots report a screen recording: no title, artist, cover, app icon or player name is given out")
        check(tab_shown(s) and bool(got) and got["live"] and got["playing"], "and the tab stays, for play and pause")
        n = len(s.events())
        send(p, set={"title": "Another secret", "art": "file://" + s.rt + "/kio-fuse-AbCdEf/../cover.png"})
        time.sleep(1.5)
        after = [e for e in s.events()[n:] if e["ev"] in ("media", "art")]
        check(bool(after) and not [e for e in after if e["ev"] == "art" or e["titleChars"] or e["art"]],
              "a new track while it is shared: still nothing, and no picture is read")
        n = len(s.events())
        t0 = time.monotonic()
        send(dots, captures=screen.replace("screen", "camera"), brand=BRAND)
        got = s.wait(lambda e: e["ev"] == "media" and e.get("hidden") is False, 9, n)
        took = time.monotonic() - t0
        # five seconds first: between the share question and the share the dots report nothing for a moment
        check(bool(got) and got["titleChars"] == len("Another secret") and 4.5 <= took <= 7,
              "the recording ends (camera and microphone go on): the title is back after %.1f s (4.5 to 7)" % took)
        n = len(s.events())
        send(dots, captures="not json", brand=BRAND)
        got = s.wait(lambda e: e["ev"] == "media" and e.get("hidden"), 5, n)
        check(bool(got) and got["titleChars"] == 0, "dots that send what cannot be read: hidden")
        send(dots, captures="[]", brand=BRAND)
        s.wait(lambda e: e["ev"] == "media" and e.get("hidden") is False, 5, n)
        # the dots could not read PipeWire: State "unknown" with an empty list is "not checked", not "no use"
        n = len(s.events())
        send(dots, captures="[]", state="unknown", brand=BRAND)
        got = s.wait(lambda e: e["ev"] == "media" and e.get("hidden"), 5, n)
        check(bool(got) and got["why"] == "unread" and got["titleChars"] == 0 and got["names"] == 0, "dots without a reading (State unknown): hidden")
        # The dots get their reading back while the screen is already shared. They send the new State
        # and the list as two messages: between the two no title may appear.
        n = len(s.events())
        send(dots, captures=screen, gap=0.4, brand=BRAND)
        got = s.wait(lambda e: e["ev"] == "media" and e.get("why") == "shared", 5, n)
        time.sleep(0.6)
        check(bool(got) and not [e for e in s.events()[n:] if e["ev"] == "media" and (not e["hidden"] or e["titleChars"] or e["names"])],
              "the dots read again during a recording (State, then the list): no title in between")
        # the dots crash in the middle of a recording: their name goes, and no title may appear
        n = len(s.events())
        dots.kill()
        dots.wait()
        got = s.wait(lambda e: e["ev"] == "media" and e.get("why") == "off", 5, n)
        time.sleep(0.5)
        check(bool(got) and not [e for e in s.events()[n:] if e["ev"] == "media" and (not e["hidden"] or e["titleChars"] or e["names"])],
              "the dots are killed during a recording: still no title or name (not known counts as shared)")
        dots = player(s, "dots", status="Stopped")
        n = len(s.events())
        send(dots, captures="[]", brand=BRAND)
        got = s.wait(lambda e: e["ev"] == "media" and e.get("hidden") is False, 12, n)
        check(bool(got) and got["titleChars"] == len("Another secret"), "new dots with a reading and no capture: the title is back")
        # dots that own their name before they can answer (a slow sign-in), and then send nothing:
        # Crest asks again by itself after some seconds
        dots.kill()
        dots.wait()
        dots = player(s, "dots", status="Stopped")
        n = len(s.events())
        send(dots, captures="[]", own_only=True, brand=BRAND)
        got = s.wait(lambda e: e["ev"] == "media" and e.get("why") == "unread", 5, n)
        check(bool(got), "dots that are there but do not answer: hidden, no reading")
        send(dots, captures="[]", announce=False, brand=BRAND)
        got = s.wait(lambda e: e["ev"] == "media" and e.get("hidden") is False, 16, n)
        check(bool(got) and got["titleChars"] == len("Another secret"), "they can answer a moment later and say nothing: Crest asks again, the title is back")
        send(p, set={"art": ""})

        send(p, set={"title": "x" * 100000})
        time.sleep(0.6)
        last = [e for e in s.events() if e["ev"] == "media"][-1]
        check(last["titleChars"] <= 200, "a title of 100000 characters is cut to %d" % last["titleChars"])

        n = len(s.events())
        before, t0 = cpu_ms(s.crest.pid), time.monotonic()
        send(p, flood=5000)
        p.stdout.readline()
        s.wait(lambda e: e["ev"] == "media" and e["titleChars"] == len("Change 5000"), 10, n)
        updates = len([e for e in s.events()[n:] if e["ev"] == "media"])
        took = time.monotonic() - t0
        check(0 < updates <= 2 + took / 0.08, "5000 changes at once: %d updates in %.1f s, %.0f ms of processor time" % (updates, took, cpu_ms(s.crest.pid) - before))

        send(p, set={"title": "No length", "length": None})
        time.sleep(1)
        start = cpu_ms(s.crest.pid)
        time.sleep(3)
        check(cpu_ms(s.crest.pid) - start <= 10, "playing without a length: %.0f ms of processor time in 3 s" % (cpu_ms(s.crest.pid) - start))

        # meeting mode: hidden while the name has an owner
        send(p, own="org.%s.Meeting1" % BRAND)
        time.sleep(0.8)
        check(not tab_shown(s), "meeting mode on: the tab is hidden")
        send(p, release="org.%s.Meeting1" % BRAND)
        time.sleep(0.8)
        check(tab_shown(s), "meeting mode off: the tab is back")

        send(p, set={"status": "Paused"})
        time.sleep(1)
        check(tab_shown(s), "just paused: the tab stays")
        time.sleep(2.8)
        check(not tab_shown(s), "long paused: the tab has gone")
        start = cpu_ms(s.crest.pid)
        time.sleep(3)
        check(cpu_ms(s.crest.pid) - start <= 10, "paused and gone: %.0f ms of processor time in 3 s" % (cpu_ms(s.crest.pid) - start))

        send(p, set={"status": "Playing"})
        time.sleep(1)
        check(tab_shown(s), "playing again: the tab is back")
        p.kill()
        p.wait()
        time.sleep(1.5)
        check(not tab_shown(s), "the player is killed: the tab goes at once")

        # a player that has its name before it answers (Firefox): asked again, so nothing is missed
        n = len(s.events())
        slow = player(s, "slow", late=0.3, title="Slow start")
        got = s.wait(lambda e: e["ev"] == "media" and e["live"] and e["titleChars"] == len("Slow start"), 4, n)
        check(bool(got) and tab_shown(s), "a player that answers a moment after it took its name: the tab is there")
        slow.kill()
        slow.wait()
        time.sleep(1)

        # a recording that is already running when Crest starts
        send(dots, captures='[{"kind":"screen","name":"Recorder","source":"program","path":null,"app_id":null,"since":0}]', brand=BRAND)
        time.sleep(0.5)
        q = player(s, "two")
        s.start_crest(binary, *extra)
        time.sleep(1.5)
        named = [e for e in s.events() if e["ev"] == "media" and (e["titleChars"] or e["art"] or e["names"] or not e["hidden"])]
        check(tab_shown(s) and bool([e for e in s.events() if e["ev"] == "media"]) and not named,
              "Crest starts during a recording: the tab is there and never named the track")
        n = len(s.events())
        send(dots, captures="[]", brand=BRAND)
        s.wait(lambda e: e["ev"] == "media" and e.get("hidden") is False, 5, n)

        # a player that sends a new large cover all the time
        big = []
        for i in range(6):
            big.append(s.rt + "/big-%d.png" % i)
            write_png(big[-1], 3000, 3000, (40 * i, 200 - 30 * i, 90))
        write_png(s.rt + "/too-big.png", 3001, 3001, (1, 2, 3))
        big.append(s.rt + "/too-big.png")
        s.toggle_and_settle()   # the panel open: the large tile asks for the picture too
        n, c0, t0 = len(s.events()), cpu_ms(s.crest.pid), time.monotonic()
        held = Held(s.crest.pid)
        send(q, artflood={"files": big, "seconds": 8, "per_second": 12})
        time.sleep(3)
        s.toggle_and_settle()
        moved = s.toggle_and_settle()
        sent = int(q.stdout.readline().split()[1])
        time.sleep(1.5)
        took, used = time.monotonic() - t0, cpu_ms(s.crest.pid) - c0
        reads = [e for e in s.events()[n:] if e["ev"] == "art"]
        peak, limit, shared = peak_mib(s.crest.pid), memory_max_mib(), libraries_shared(s.crest.pid)
        pss, own = held.stop()
        check(0 < len(reads) <= took + 1, "%d large covers in 8 s: %d picture(s) read in %.1f s (at most one a second)" % (sent, len(reads), took))
        check(not [e for e in reads if e["w"] > 1212 or e["h"] > 1212], "none is kept larger than the tile at 300 %% (largest %s px)"
              % max([max(e["w"], e["h"]) for e in reads] or [0]))
        check(used <= 0.5 * took * 1000, "cover flood: %.0f ms of processor time in %.1f s (limit half of one core)" % (used, took))
        check(moved is not None and moved["maxMs"] <= 50, "cover flood: Crest still opens and closes (longest frame %.1f ms)" % (moved["maxMs"] if moved else -1))
        # 27 Dec, Home against the old panel at the peak: VmRSS 130.7/116.2, RssAnon 57.9/55.6, RssFile 69.1/56.9, Pss 68.0/63.8 MiB. The extra is almost
        # only Plasma library pages the desktop has loaded anyway, so Pss counts (limit 72); with no other process mapping them, RssAnon + RssShmem (limit 66).
        if shared:
            check(0 < pss <= 72, "cover flood: at most %.1f MiB Pss held at once (limit 72; VmRSS %.0f MiB, MemoryMax=%sM)" % (pss, peak, limit))
        else:
            check(0 < own <= 66, "cover flood: at most %.1f MiB RssAnon + RssShmem held at once (limit 66, no other process maps the libraries; VmRSS %.0f MiB, MemoryMax=%sM)"
                  % (own, peak, limit))
        s.set_panel(False)
        send(q, set={"title": "La mer", "art": ""})
        time.sleep(1.5)
        # what is made once has been made after thirty openings; a leak goes on
        for _ in range(30):
            s.toggle_and_settle()
            s.toggle_and_settle()
        pss3, anon3 = s.memory()
        for _ in range(27):
            s.toggle_and_settle()
            s.toggle_and_settle()
        time.sleep(0.5)
        pss30, anon30 = s.memory()
        s.toggle_and_settle()
        time.sleep(1)
        openp = s.memory()[0]
        s.toggle_and_settle()
        check(openp <= 70, "open with music: %.1f MiB PSS (limit 70)" % openp)
        check(anon30 - anon3 <= 1.0, "30 openings with music: private memory %.1f MiB after 30, %.1f after 57" % (anon3, anon30))
        slow = [e for e in s.events() if e["ev"] == "frames" and e["maxMs"] > 25]
        print("NOTE  frames over 25 ms with music: %d of %d motions, worst %.1f ms%s"
              % (len(slow), len([e for e in s.events() if e["ev"] == "frames"]), max(e["maxMs"] for e in s.events() if e["ev"] == "frames"),
                 "".join("; %s frame %d of %d" % (e["label"], e["dts"].index(max(e["dts"])) + 1, e["n"]) for e in slow[:4])))
        send(q, quit=True)
        warn = [e for e in s.events() if e["ev"] in ("qt-warning", "qt-error", "qml-error") and not any(n in e.get("msg", "") for n in NOT_HERE)]
        check(not warn, "no Qt or QML warnings with players (%s)" % (warn[0]["msg"] if warn else "none"))
    finally:
        s.close()

    qml = shutil.which("qml6") or shutil.which("qml")
    if not (qml and shutil.which("spectacle") and os.path.isdir("/usr/lib/qt6/qml/org/kde/layershell")):
        print("SKIP  bar height: needs qml, spectacle and the layer-shell QML module")
        return
    for bar in (36, 48):
        s = Session(1)
        try:
            path = os.path.join(s.home, "bar.qml")
            with open(path, "w") as f:
                f.write(BAR % (bar, bar))
            s.procs.append(subprocess.Popen([qml, path], env=s.env, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL))
            time.sleep(1.5)
            s.start_crest(binary, *extra)
            player(s, "one")
            time.sleep(2)
            shot = os.path.join(s.home, "bar.png")
            subprocess.run(["spectacle", "-b", "-n", "-f", "-o", shot], env=s.env, capture_output=True, timeout=20)
            rows = read_png(shot)
            col = [y for y in range(120) if rows[y][960][:3] != (0x20, 0x30, 0x40) and rows[y][960][3] > 128]
            check(bool(col) and col[0] == bar, "bar %d px high: the tab starts at y %s" % (bar, col[0] if col else None))
        finally:
            s.close()


def read_png(path):
    """Rows of (r, g, b, a) from an 8-bit RGB or RGBA PNG without interlacing."""
    data = open(path, "rb").read()
    pos, idat, w = 8, b"", 0
    while pos < len(data):
        n, kind = struct.unpack(">I4s", data[pos:pos + 8])
        body = data[pos + 8:pos + 8 + n]
        if kind == b"IHDR":
            w, h, depth, colour, _, _, lace = struct.unpack(">IIBBBBB", body)
            if depth != 8 or colour not in (2, 6) or lace:
                raise ValueError("unsupported PNG")
            bpp = 4 if colour == 6 else 3
        elif kind == b"IDAT":
            idat += body
        pos += 12 + n
    raw = zlib.decompress(idat)
    stride = w * bpp
    rows, prev = [], bytearray(stride)
    for y in range(h):
        f = raw[y * (stride + 1)]
        cur = bytearray(raw[y * (stride + 1) + 1:(y + 1) * (stride + 1)])
        for i in range(stride):
            a = cur[i - bpp] if i >= bpp else 0
            b = prev[i]
            c = prev[i - bpp] if i >= bpp else 0
            if f == 1:
                cur[i] = (cur[i] + a) & 255
            elif f == 2:
                cur[i] = (cur[i] + b) & 255
            elif f == 3:
                cur[i] = (cur[i] + (a + b) // 2) & 255
            elif f == 4:
                p = a + b - c
                pa, pb, pc = abs(p - a), abs(p - b), abs(p - c)
                cur[i] = (cur[i] + (a if pa <= pb and pa <= pc else b if pb <= pc else c)) & 255
        rows.append([tuple(cur[x * bpp:x * bpp + bpp]) + ((255,) if bpp == 3 else ()) for x in range(w)])
        prev = cur
    return rows


def edge_run(pixels, face):
    """Walks from outside to the face. Returns (edge pixels, half-covered pixels) met on the way."""
    edge = partial = 0
    for r, g, b, a in pixels:
        if a <= 8:
            if edge or partial:
                return edge, partial + 1   # a hole inside the outline
            continue
        if a < 250:
            partial += 1
        elif max(abs(r - face[0]), abs(g - face[1]), abs(b - face[2])) > 6:
            edge += 1
        else:
            return edge, partial
    return edge, partial


def growth_check(s):
    """Private memory over 501 openings (one has been made). QML's own heap still grows by whole segments
    during the first few hundred, up to about 1 MiB, and then stops; what is left behind at each opening
    goes on in a straight line. So the last 200 count, and when they grew, 200 more: a late segment
    is over by then, a leak is not."""
    made, seen = 1, []

    def upto(n):
        nonlocal made
        for _ in range(n - made):
            s.toggle_and_settle()
            s.toggle_and_settle()
        made = n
        time.sleep(0.5)
        seen.append((n,) + s.memory())
        return seen[-1][2]
    for n in (51, 151):
        upto(n)
    before, after = upto(301), upto(501)
    if after - before > 0.5:
        before, after = after, upto(701)
    check(after - before <= 0.5, "no steady growth per opening: private memory %s; the last 200 openings: %+.2f MiB (limit 0.5)"
          % (", ".join("%.1f MiB after %d (PSS %.1f)" % (anon, n, pss) for n, pss, anon in seen), after - before))


def skip(what):
    """Not run here. In CI that is a failure: a test nobody runs proves nothing."""
    print("SKIP: needs " + what)
    return 1 if os.environ.get("CI") else 0


def main():
    global BRAND
    argv, extra = sys.argv[1:], []
    if "--" in argv:   # what follows goes to Crest
        argv, extra = argv[:argv.index("--")], argv[argv.index("--") + 1:]
    args = [a for a in argv if not a.startswith("--")]
    if "--brand" in argv:
        BRAND = argv[argv.index("--brand") + 1]
        args = [a for a in args if a != BRAND]
    if not args:
        return skip("a Crest built with -DCREST_TEST_HOOKS=ON")
    if len(args) != 1 or not os.access(args[0], os.X_OK):
        print(__doc__)
        return 2
    binary = os.path.abspath(args[0])
    missing = [t for t in ("kwin_wayland", "dbus-daemon", "gdbus") if not shutil.which(t)]
    if missing:
        return skip(", ".join(missing))
    real_bus = "/run/user/%d/bus" % os.getuid()
    had_bus = os.stat(real_bus).st_ino if os.path.exists(real_bus) else None

    # ---- two screens: idle, first opening, memory, turning round, screen choice ----
    s = Session(2)
    try:
        s.start_crest(binary, *extra)
        start = s.wait(lambda e: e["ev"] == "start", 1)
        check(start["renderer"] == "software", "Crest draws with the software renderer (got %s)" % start["renderer"])
        with open("/proc/%d/maps" % s.crest.pid) as f:
            check("libEGL_" not in f.read(), "no graphics driver is loaded")
        time.sleep(2)
        pss0, anon0 = s.memory()
        check(not [e for e in s.events() if e["ev"] == "visible" and e["v"]], "idle: no window was mapped")
        check(pss0 <= 40, "idle: %.1f MiB PSS (limit 40)" % pss0)

        n = len(s.events())
        fr = s.toggle_and_settle()
        first = s.wait(lambda e: e["ev"] == "firstFrame", 1, n)
        check(first is not None and first["ms"] <= 25, "first opening: first frame after %.1f ms (limit 25)" % (first["ms"] if first else -1))
        check(fr is not None and fr["maxMs"] <= 2 * REFRESH_MS,
              "first opening: longest frame %.1f ms (limit %.1f, two refresh intervals; the VM limit is 25)" % (fr["maxMs"] if fr else -1, 2 * REFRESH_MS))
        r0 = read_bytes(s.crest.pid)
        time.sleep(3)
        r1 = read_bytes(s.crest.pid)
        check(r1 - r0 > 3000, "open on Home: the numbers for System are read (%d bytes in 3 s)" % (r1 - r0))
        s.toggle_and_settle()
        time.sleep(1)
        r0 = read_bytes(s.crest.pid)
        time.sleep(3)
        r1 = read_bytes(s.crest.pid)
        check(r1 - r0 < 500, "shut: nothing is read any more (%d bytes in 3 s)" % (r1 - r0))
        pss1, anon1 = s.memory()
        check(pss1 <= 70, "after the first opening and closing: %.1f MiB PSS (limit 70)" % pss1)
        growth_check(s)

        # a second press 150 ms after the closing press turns the motion round at once
        s.set_panel(True)
        n = len(s.events())
        s.test("Toggle")
        time.sleep(0.15)
        s.test("Toggle")
        s.wait(lambda e: e["ev"] == "frames" and e["reason"] == "settled", 5, n)
        ev = s.events()[n:]
        presses = [e for e in ev if e["ev"] == "toggle"]
        opened = [e for e in ev if e["ev"] == "begin" and e["label"] == "open" and len(presses) == 2 and e["t"] >= presses[1]["t"]]
        ok = len(presses) == 2 and bool(opened)
        late = opened[0]["t"] - presses[1]["t"] if ok else -1
        check(ok and late <= 30, "turning round: the reopening begins %.1f ms after the second press (limit 30)" % late)
        trace_before = [e for e in ev if ok and e["ev"] == "tr" and e["t"] < opened[0]["t"]]
        trace_after = [e for e in ev if ok and e["ev"] == "tr" and e["t"] >= opened[0]["t"]]
        if trace_before and trace_after:
            before, after = trace_before[-1], trace_after[0]
            step = abs(after["p"] - before["p"])
            check(0.02 < before["p"] < 0.98 and step <= abs(before["vp"]) * 2 * REFRESH_MS / 1000 + 0.02,
                  "turning round: from where it is (p %.3f -> %.3f, speed %.2f -> %.2f per s)" % (before["p"], after["p"], before["vp"], after["vp"]))

        # the panel opens on KWin's active output
        for screen in (1, 0, 1):
            s.set_panel(False)
            s.switch_to_screen(screen)
            want = s.active_output()
            n = len(s.events())
            s.toggle_and_settle()
            got = s.wait(lambda e: e["ev"] == "toggle", 1, n)
            check(got is not None and got["screen"] == want, "screen %d active (%s): the panel opens on %s" % (screen, want, got["screen"] if got else None))
        warn = [e for e in s.events() if e["ev"] in ("qt-warning", "qt-error", "qml-error") and not any(n in e.get("msg", "") for n in NOT_HERE)]
        check(not warn, "no Qt or QML warnings (%s)" % (warn[0]["msg"] if warn else "none"))
    finally:
        s.close()

    # ---- one screen: the outline is one device pixel wide at 100, 125, 150 and 250 % ----
    if not (shutil.which("kscreen-doctor") and shutil.which("spectacle")):
        print("SKIP  edges: needs kscreen-doctor and spectacle")
    else:
        s = Session(1)
        try:
            for scale in ("1", "1.25", "1.5", "2.5"):   # at 250 % the screen is narrower than the full panel
                subprocess.run(["kscreen-doctor", "output.Virtual-0.scale." + scale], env=s.env, capture_output=True, timeout=15)
                time.sleep(1)
                s.start_crest(binary, *extra)
                s.toggle_and_settle()
                time.sleep(0.3)
                shot = os.path.join(s.home, "shot-%s.png" % scale)
                subprocess.run(["spectacle", "-b", "-n", "-f", "-o", shot], env=s.env, capture_output=True, timeout=20)
                if not os.path.exists(shot):
                    check(False, "%d %%: no screenshot" % (float(scale) * 100))
                    continue
                rows = read_png(shot)
                k = float(scale)
                solid = [(x, y) for y, row in enumerate(rows) for x, px in enumerate(row) if px[3] > 128]
                if not solid:
                    check(False, "%d %%: the panel is not in the screenshot" % (float(scale) * 100))
                    continue
                x0, x1 = min(p[0] for p in solid), max(p[0] for p in solid)
                y1 = max(p[1] for p in solid)
                check(x0 > 0 and x1 < len(rows[0]) - 1, "%d %%: the panel is inside the screen (%d to %d of %d)" % (k * 100, x0, x1, len(rows[0])))
                face = rows[int(50 * k)][(x0 + x1) // 2]
                col = x1 - int(300 * k)   # through the straight part of the lower edge
                mid = int(180 * k)        # through both walls
                runs = {
                    "lower edge": edge_run([rows[y][col] for y in range(min(len(rows) - 1, y1 + 4), 0, -1)], face),
                    "right wall": edge_run([rows[mid][x] for x in range(min(len(rows[0]) - 1, x1 + 4), 0, -1)], face),
                    # inside the left wall lies the tile (or the picture), not the bare face
                    "left wall": edge_run([rows[mid][x] for x in range(max(0, x0 - 4), len(rows[0]))], rows[mid][x0 + int(20 * k)]),
                }
                for name, (edge, partial) in runs.items():
                    check(edge == 1 and partial == 0, "%s %%: %s is %d edge pixel(s) and %d half-covered" % (int(k * 100), name, edge, partial))
        finally:
            s.close()

    try:
        import gi  # noqa: F401
    except ImportError:
        print("SKIP  media: needs PyGObject for the stand-in player")
    else:
        media_checks(binary, extra)

    check((os.stat(real_bus).st_ino if os.path.exists(real_bus) else None) == had_bus, "the real session bus socket is as it was")
    print("%d failed" % len(fails) if fails else "all passed")
    return 1 if fails else 0


if __name__ == "__main__":
    sys.exit(main())
