#!/usr/bin/env python3
"""Crest in a real, hidden KWin session: memory, first frame, turning round, screen choice, edges.

The QML tests check the maths. This script starts a KWin of its own (virtual outputs, nothing on
any real screen) and drives a Crest built with -DCREST_TEST_HOOKS=ON through its test bus name:

  cmake -S desktop/nizho-crest -B BUILD -DCREST_TEST_HOOKS=ON && cmake --build BUILD
  scripts/test-crest-live.py BUILD/nizho-crest [--brand arka] [-- arguments for Crest]

A stand-in player (crest-fake-player.py, needs PyGObject) checks the media tab: it comes and goes
with the music, survives a player that vanishes or floods, costs no processor time while nothing
moves, hides in meeting mode and sits below a bar of 36 or 48 px.

It needs kwin_wayland, dbus-daemon and gdbus; the edge check also needs kscreen-doctor and
spectacle. Without them it prints SKIP and leaves with 0 (the CI container has no KWin).

It never touches the real session: HOME and XDG_RUNTIME_DIR are new temporary directories (0700),
the bus is a new dbus-daemon on unix:tmpdir=/tmp, the environment is built from nothing, and only
the processes it started are stopped. It refuses to run if its bus address is under /run/user.

OpenGL is forced to Mesa's llvmpipe, the driver of a virtual machine, so the limits are the ones of
the VM checkpoint: after the first opening at most 70 MiB, no growth per opening, first frame within
25 ms, a second press of the shortcut turns the motion round within 30 ms, the panel opens on
KWin's active output, and the outline is one device pixel wide at 100, 125 and 150 %.
Numbers from this script are host numbers, not numbers of the image.
"""
import json
import os
import shutil
import struct
import subprocess
import sys
import tempfile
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

    def __init__(self, outputs):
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
        out = []
        with open(self.log, errors="replace") as f:
            for line in f:
                i = line.find("J {")
                if i >= 0:
                    try:
                        out.append(json.loads(line[i + 2:]))
                    except ValueError:
                        pass
        return out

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
        for d in (self.home, self.rt):
            shutil.rmtree(d, ignore_errors=True)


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


def cpu_ms(pid):
    with open("/proc/%d/stat" % pid) as f:
        fields = f.read().rsplit(")", 1)[1].split()
    return (int(fields[11]) + int(fields[12])) * 1000 / os.sysconf("SC_CLK_TCK")


def tab_shown(s):
    last = [e for e in s.events() if e["ev"] == "visible"]
    return bool(last) and last[-1]["v"]


def media_checks(binary, extra):
    s = Session(1)
    try:
        s.env["CREST_LINGER_MS"] = "2500"
        s.start_crest(binary, *extra)
        art = s.home + "/art.png"   # not a place a player may use
        start = cpu_ms(s.crest.pid)
        time.sleep(3)
        check(not tab_shown(s) and cpu_ms(s.crest.pid) - start <= 10, "nothing plays: no window, %.0f ms of processor time in 3 s" % (cpu_ms(s.crest.pid) - start))

        p = player(s, "one", art="file:///etc/hostname")
        time.sleep(1.5)
        last = [e for e in s.events() if e["ev"] == "media"][-1]
        check(tab_shown(s) and last["live"], "a player starts: the tab is there")
        check(not last["art"], "a picture address outside the allowed places is not taken")
        for url in ("http://example.invalid/a.png", "file://otherhost/tmp/a.png", "file://" + art):
            send(p, set={"art": url})
            time.sleep(0.4)
        check(not [e for e in s.events() if e["ev"] == "media" and e["art"]], "no network, other-host or missing picture is taken")
        fifo = s.rt + "/pipe.png"
        os.mkfifo(fifo)
        svg = s.rt + "/a.svg"
        with open(svg, "w") as f:
            f.write('<svg xmlns="http://www.w3.org/2000/svg" width="9" height="9"/>')
        for url in ("file://" + fifo, "file://" + svg):
            send(p, set={"art": url})
            time.sleep(0.8)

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

        q = player(s, "two")
        time.sleep(1.5)
        for _ in range(3):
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
        check(anon30 - anon3 <= 1.0, "30 openings with music: private memory %.1f MiB after 3, %.1f after 30" % (anon3, anon30))
        slow = [e for e in s.events() if e["ev"] == "frames" and e["maxMs"] > 25]
        print("NOTE  frames over 25 ms with music: %d of %d motions, worst %.1f ms"
              % (len(slow), len([e for e in s.events() if e["ev"] == "frames"]), max(e["maxMs"] for e in s.events() if e["ev"] == "frames")))
        send(q, quit=True)
        warn = [e for e in s.events() if e["ev"] in ("qt-warning", "qt-error", "qml-error")]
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


def main():
    global BRAND
    argv, extra = sys.argv[1:], []
    if "--" in argv:   # what follows goes to Crest
        argv, extra = argv[:argv.index("--")], argv[argv.index("--") + 1:]
    args = [a for a in argv if not a.startswith("--")]
    if "--brand" in argv:
        BRAND = argv[argv.index("--brand") + 1]
        args = [a for a in args if a != BRAND]
    if len(args) != 1 or not os.access(args[0], os.X_OK):
        print(__doc__)
        return 2
    binary = os.path.abspath(args[0])
    missing = [t for t in ("kwin_wayland", "dbus-daemon", "gdbus") if not shutil.which(t)]
    if missing:
        print("SKIP: needs " + ", ".join(missing))
        return 0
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
        s.toggle_and_settle()
        time.sleep(0.5)
        pss1, anon1 = s.memory()
        check(pss1 <= 70, "after the first opening and closing: %.1f MiB PSS (limit 70)" % pss1)
        for _ in range(10):
            s.toggle_and_settle(); s.toggle_and_settle()
        time.sleep(0.5)
        pss11, anon11 = s.memory()
        for _ in range(20):
            s.toggle_and_settle(); s.toggle_and_settle()
        time.sleep(0.5)
        pss31, anon31 = s.memory()
        check(anon31 - anon11 <= 0.5, "no growth per opening: private memory %.1f MiB after 11 openings, %.1f after 31 (PSS %.1f, %.1f)"
              % (anon11, anon31, pss11, pss31))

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
        warn = [e for e in s.events() if e["ev"] in ("qt-warning", "qt-error", "qml-error")]
        check(not warn, "no Qt or QML warnings (%s)" % (warn[0]["msg"] if warn else "none"))
    finally:
        s.close()

    # ---- one screen: the outline is one device pixel wide at 100, 125 and 150 % ----
    if not (shutil.which("kscreen-doctor") and shutil.which("spectacle")):
        print("SKIP  edges: needs kscreen-doctor and spectacle")
    else:
        s = Session(1)
        try:
            for scale in ("1", "1.25", "1.5"):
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
