#!/usr/bin/env python3
"""Check nizho-screen-saver-view as an overlay: it covers every screen, ends on input without
passing it on, ends when the screens change or go off, and refuses to draw without a graphics card.

Runs on a hidden nested KWin with two screens of different size and scale, with its own runtime
folder, home and message bus; nothing of the running session is used. Input is sent with KWin's
fake-input protocol, so it cannot stand in for real hardware (no touchpad gestures, pen or lid).
Needs kwin_wayland, dbus-daemon, kscreen-doctor, qml6, python-gobject, numpy, Pillow, and cmake
with Qt 6 and LayerShellQt when no program is given.

Run: python3 scripts/test-screen-saver-overlay.py [--bin PROGRAM] [--keep FOLDER]
"""

import argparse
import importlib.util
import os
from pathlib import Path
import re
import shutil
import socket
import struct
import subprocess
import sys
import tempfile
import threading
import time

sys.dont_write_bytecode = True
ROOT = Path(__file__).resolve().parent.parent
_spec = importlib.util.spec_from_file_location("frames", ROOT / "scripts" / "test-screen-saver-frames.py")
frames = importlib.util.module_from_spec(_spec)
_spec.loader.exec_module(frames)

from gi.repository import Gio, GLib
from PIL import Image

SCREENS = {"Virtual-0": (2560, 1600, 1.5), "Virtual-1": (1920, 1080, 1.25)}
POINTS = {"Virtual-0": (400, 400), "Virtual-1": (2200, 400)}
KEY_ENTER, KEY_A, KEY_LEFTSHIFT, BTN_LEFT, BTN_RIGHT = 28, 30, 42, 0x110, 0x111

# The window underneath, one a screen: magenta, and it says what input reaches it.
VICTIM = """import QtQuick
import QtQuick.Window
Window {
    visible: true
    visibility: Window.FullScreen
    color: "#ff00ff"
    Item {
        anchors.fill: parent
        focus: true
        Keys.onPressed: e => console.log("got key press")
        Keys.onReleased: e => console.log("got key release")
        MultiPointTouchArea { anchors.fill: parent; mouseEnabled: false; onPressed: console.log("got touch") }
        MouseArea {
            anchors.fill: parent
            acceptedButtons: Qt.AllButtons
            onPressed: console.log("got button press")
            onReleased: console.log("got button release")
            onWheel: w => console.log("got wheel")
        }
    }
    Component.onCompleted: console.log("ready")
}
"""


class FakeInput:
    """Just enough of the Wayland wire protocol for org_kde_kwin_fake_input."""

    def __init__(self, path):
        self.sock = socket.socket(socket.AF_UNIX)
        self.sock.connect(path)
        self.buffer = b""
        self.send(1, 1, struct.pack("I", 2))                  # wl_display.get_registry
        self.send(1, 0, struct.pack("I", 3))                  # wl_display.sync
        name = None
        while True:
            obj, opcode, body = self.receive()
            if obj == 3:
                break
            if obj == 2 and opcode == 0:
                number, length = struct.unpack_from("II", body)
                if body[8:8 + length - 1] == b"org_kde_kwin_fake_input":
                    name = number
        if name is None:
            sys.exit("KWin offers no fake input")
        self.send(2, 0, struct.pack("I", name) + self.string("org_kde_kwin_fake_input") + struct.pack("II", 4, 4))
        self.send(4, 0, self.string("test") + self.string("test"))    # authenticate

    @staticmethod
    def string(text):
        data = text.encode() + b"\0"
        return struct.pack("I", len(data)) + data + b"\0" * (-len(data) % 4)

    def send(self, obj, opcode, body=b""):
        self.sock.sendall(struct.pack("II", obj, (8 + len(body)) << 16 | opcode) + body)

    def receive(self):
        while len(self.buffer) < 8 or len(self.buffer) < struct.unpack_from("II", self.buffer)[1] >> 16:
            self.buffer += self.sock.recv(4096)
        obj, word = struct.unpack_from("II", self.buffer)
        body, self.buffer = self.buffer[8:word >> 16], self.buffer[word >> 16:]
        return obj, word & 0xffff, body

    @staticmethod
    def fixed(*values):
        return struct.pack("i" * len(values), *(round(v * 256) for v in values))

    def key(self, code, down):
        self.send(4, 10, struct.pack("II", code, down))

    def button(self, code, down):
        self.send(4, 2, struct.pack("II", code, down))

    def wheel(self):
        self.send(4, 3, struct.pack("I", 0) + self.fixed(15))

    def touch(self, x, y):
        self.send(4, 4, struct.pack("I", 0) + self.fixed(x, y))
        self.send(4, 8)

    def lift(self):
        self.send(4, 6, struct.pack("I", 0))
        self.send(4, 8)

    def move(self, dx, dy):
        self.send(4, 1, self.fixed(dx, dy))

    def warp(self, x, y):
        self.send(4, 9, self.fixed(x, y))


class Hidden:
    def __init__(self, work, program, locks=False):
        """locks: with KWin's real lock screen, which test-screen-saver-live.py needs."""
        self.work, self.program = work, program
        env = frames.environment(work)
        # Never this computer's logind, which would be told that its session is locked.
        env["DBUS_SYSTEM_BUS_ADDRESS"] = "unix:path=/nonexistent"
        del env["NIZHO_SAVER_ALLOW_SOFTWARE"]
        (work / "bus.conf").write_text(frames.BUS)
        self.bus = subprocess.Popen(["dbus-daemon", f"--config-file={work / 'bus.conf'}", "--print-address=1",
                                     "--nofork"], env=env, stdout=subprocess.PIPE, text=True)
        env["DBUS_SESSION_BUS_ADDRESS"] = self.address = self.bus.stdout.readline().strip()
        width, height = SCREENS["Virtual-0"][:2]
        with open(work / "kwin.log", "w") as log:
            self.kwin = subprocess.Popen(
                ["kwin_wayland", "--virtual", "--width", str(width), "--height", str(height), "--output-count", "2",
                 "--socket", "saver-test", "--no-global-shortcuts", *([] if locks else ["--no-lockscreen"])],
                env=dict(env, KWIN_WAYLAND_NO_PERMISSION_CHECKS="1", KWIN_SCREENSHOT_NO_PERMISSION_CHECKS="1"),
                stdout=log, stderr=log)
        self.children = []
        path = work / "run" / "saver-test"
        for _ in range(200):
            if path.exists():
                break
            time.sleep(.1)
        time.sleep(1)
        self.env = dict(env, WAYLAND_DISPLAY="saver-test", QT_QPA_PLATFORM="wayland", XDG_SESSION_TYPE="wayland",
                        XDG_CURRENT_DESKTOP="KDE", KSCREEN_BACKEND_INPROCESS="1", QT_FORCE_STDERR_LOGGING="1")
        w, h = SCREENS["Virtual-1"][:2]
        self.doctor(f"output.Virtual-1.addCustomMode.{w}.{h}.60000.full")
        mode = re.search(r"(\d+):%dx%d" % (w, h), self.doctor("-o")).group(1)
        self.doctor(f"output.Virtual-1.mode.{mode}", "output.Virtual-0.scale.1.5", "output.Virtual-1.scale.1.25",
                    "output.Virtual-0.position.0,0", "output.Virtual-1.position.1707,0")
        self.input = FakeInput(str(path))

    def doctor(self, *args):
        r = subprocess.run(["kscreen-doctor", *args], env=self.env, capture_output=True, text=True, timeout=30)
        time.sleep(.5)
        return re.sub(r"\x1b\[[0-9;]*m", "", r.stdout + r.stderr)

    def sizes(self, small):
        """Both screens at 640x400 and scale 1, or back at their own sizes. For checks of the program's own times:
        with large screens they would say how fast this computer's processor draws."""
        if small:
            self.doctor(*(f"output.{name}.addCustomMode.640.400.60000.full" for name in SCREENS))
        for name, (width, height, scale) in SCREENS.items():
            size, scale = ("640x400", 1) if small else (f"{width}x{height}", scale)
            mode = re.search(rf"Output: \d+ {name} .*?(\d+):{size}@", self.doctor("-o"), re.S).group(1)
            self.doctor(f"output.{name}.mode.{mode}", f"output.{name}.scale.{scale}")
        self.doctor("output.Virtual-0.position.0,0", f"output.Virtual-1.position.{640 if small else 1707},0")

    def start(self, command, log, **env):
        with open(self.work / log, "w") as out:
            process = subprocess.Popen(command, env=dict(self.env, **env), stdout=out, stderr=out)
        self.children.append(process)
        return process

    def saver(self, *args, log="saver.log", wait=1.5, **env):
        env.setdefault("NIZHO_SAVER_ALLOW_SOFTWARE", "1")
        process = self.start([self.program, *args], log, **env)
        time.sleep(wait)
        return process

    def preview(self):
        """The saver in preview, as soon as it is on the screen and has the keyboard: how long that takes differs."""
        process = self.saver("--preview", log="preview.log", wait=0, WAYLAND_DEBUG="1")
        end = time.monotonic() + 15
        while time.monotonic() < end and not re.search(r"wl_keyboard[#@]\d+\.enter\(", (self.work / "preview.log").read_text()):
            time.sleep(.02)
        return process

    def connect(self):
        return Gio.DBusConnection.new_for_address_sync(
            self.address, Gio.DBusConnectionFlags.AUTHENTICATION_CLIENT
            | Gio.DBusConnectionFlags.MESSAGE_BUS_CONNECTION, None, None)

    def place(self, pid, screen, full=True):
        """Moves this program's window to a screen, full screen or maximised, with a KWin script."""
        script = self.work / f"place-{pid}.js"
        script.write_text("""for (const w of workspace.windowList()) if (w.pid === %d) {
            w.fullScreen = false;
            workspace.sendClientToScreen(w, workspace.screens.find(s => s.name === "%s"));
            w.fullScreen = %s;
            workspace.activeWindow = w;
        }""" % (pid, screen, "true" if full else "false"))
        bus = self.connect()
        for method, args in (("loadScript", GLib.Variant("(ss)", (str(script), script.name))), ("start", None)):
            bus.call_sync("org.kde.KWin", "/Scripting", "org.kde.kwin.Scripting", method, args, None,
                          Gio.DBusCallFlags.NONE, 10000, None)
        time.sleep(1)

    def capture(self, screen):
        """What the compositor shows on this screen, in its own pixels. When pipes are small (the kernel
        gives a user with many open pipes only one or two pages each) KWin drops the end of the last row:
        that row is taken from the one above. Anything shorter is asked for again."""
        for _ in range(5):
            info, data = self.capture_once(screen)
            stride, whole = info["stride"], info["stride"] * info["height"]
            if len(data) > whole - stride:
                data = data[:whole - stride] + data[whole - 2 * stride:whole - stride] if len(data) < whole else data
                break
        order = "RGBA" if info["format"] >= 16 else "BGRA"
        return Image.frombuffer("RGBA", (info["width"], info["height"]), data, "raw", order,
                                info["stride"], 1).convert("RGB")

    def capture_once(self, screen):
        bus = self.connect()
        read, write = os.pipe()
        data = bytearray()

        def drain():
            while chunk := os.read(read, 1 << 20):
                data.extend(chunk)

        reader = threading.Thread(target=drain, daemon=True)     # a refused picture must not keep the test alive
        reader.start()
        descriptors = Gio.UnixFDList.new()
        handle = descriptors.append(write)
        os.close(write)
        reply, _ = bus.call_with_unix_fd_list_sync(
            "org.kde.KWin", "/org/kde/KWin/ScreenShot2", "org.kde.KWin.ScreenShot2", "CaptureScreen",
            GLib.Variant("(sa{sv}h)", (screen, {"native-resolution": GLib.Variant("b", True)}, handle)),
            None, Gio.DBusCallFlags.NONE, 30000, descriptors, None)
        del descriptors
        reader.join(60)     # 16 MB written by a compositor that draws on the processor
        os.close(read)
        return reply.unpack()[0], bytes(data)

    def stop(self):
        for process in [*self.children, self.kwin, self.bus]:    # only what this object started
            if process.poll() is None:
                process.terminate()
                try:
                    process.wait(10)
                except subprocess.TimeoutExpired:
                    process.kill()
                    process.wait()


def magenta(image):
    return sum(1 for r, g, b in image.get_flattened_data() if r > 200 and g < 60 and b > 200)


def ended(process, within=3):
    start = time.monotonic()
    try:
        return process.wait(within), time.monotonic() - start
    except subprocess.TimeoutExpired:
        return None, within


class Checks:
    def __init__(self):
        self.failed = 0

    def __call__(self, name, good, detail=""):
        self.failed += not good
        print(f"  {'ok  ' if good else 'FAIL'}  {name}" + (f"  ({detail})" if detail else ""), flush=True)


def run(h, check, keep):
    (h.work / "victim.qml").write_text(VICTIM)
    logs = [h.work / "victim-1.log", h.work / "victim-2.log"]
    for number, (log, name) in enumerate(zip(logs, SCREENS)):
        h.start(["qml6", str(h.work / "victim.qml")], log.name)
        for _ in range(100):
            if "ready" in log.read_text():
                break
            time.sleep(.1)
        time.sleep(1)
        h.place(h.children[-1].pid, name)

    def use(screen):
        """Work in the window on this screen, as a person would: pointer on it, one click."""
        h.input.warp(*POINTS[screen])
        h.input.button(BTN_LEFT, 1)
        h.input.button(BTN_LEFT, 0)
        time.sleep(.4)

    use("Virtual-0")
    h.input.key(KEY_A, 1)
    h.input.key(KEY_A, 0)
    time.sleep(.5)

    def reached():
        return "".join(log.read_text() for log in logs)

    def got():
        return len(re.findall("got ", reached()))

    check("the window underneath gets keys and clicks before the saver",
          "got key press" in reached() and "got button press" in reached())
    for name, (width, height, _) in SCREENS.items():
        count = magenta(h.capture(name))
        check(f"a window lies underneath on {name}", count > width * height / 2, f"{count} magenta pixels")

    # Both screens covered.
    saver = h.saver(wait=4)
    for name, (width, height, scale) in SCREENS.items():
        shot = h.capture(name)
        if keep:
            shot.save(Path(keep) / f"overlay-{name}.png")
        count = magenta(shot)
        check(f"{name} {width}x{height} at {scale} is covered", shot.size == (width, height) and count == 0,
              f"captured {shot.size[0]}x{shot.size[1]}, {count} pixels of the window underneath")
    h.input.key(KEY_A, 1)
    h.input.key(KEY_A, 0)
    ended(saver)

    def key(code):
        return lambda: (h.input.key(code, 1), time.sleep(.1), h.input.key(code, 0))

    def button(code):
        return lambda: (h.input.button(code, 1), time.sleep(.1), h.input.button(code, 0))

    def tap(x, y):
        return lambda: (h.input.touch(x, y), time.sleep(.1), h.input.lift())

    def scroll():
        for _ in range(5):
            h.input.wheel()
            time.sleep(.05)

    for name, send in (("Enter", key(KEY_ENTER)), ("a letter", key(KEY_A)), ("Shift alone", key(KEY_LEFTSHIFT)),
                       ("left button", button(BTN_LEFT)), ("right button", button(BTN_RIGHT)), ("wheel", scroll),
                       ("touch on the first screen", tap(300, 300)), ("touch on the second screen", tap(2000, 300)),
                       ("pointer moved 20 px", lambda: h.input.move(20, 0)),
                       ("pointer moved to the other screen", lambda: h.input.warp(2200, 500))):
        use("Virtual-0")
        saver = h.saver()
        before, alive = got(), saver.poll() is None
        send()
        code, took = ended(saver)
        time.sleep(.5)
        passed = got() - before
        detail = f"exit {code} after {took:.2f} s, {passed} events reached the window"
        if "pointer" not in name:    # the same input again, now that the saver has gone: it must arrive
            send()
            time.sleep(.5)
            again = got() - before - passed
            detail += f", {again} when sent again without the saver"
            alive = alive and again > 0
        check(f"ends on {name}, nothing passed on", alive and code == 0 and passed == 0, detail)

    # Typing goes back to the window it was taken from, on either screen.
    for screen, log in zip(SCREENS, logs):
        for how, send in (("a key", key(KEY_A)), ("the pointer", lambda: h.input.move(20, 0))):
            use(screen)
            saver = h.saver()
            send()
            code, _ = ended(saver)
            time.sleep(.5)
            before = log.read_text().count("got key press")
            key(KEY_A)()
            time.sleep(.5)
            check(f"keys return to the window on {screen} after ending with {how}",
                  code == 0 and log.read_text().count("got key press") == before + 1)

    # Held input: it stays until the release, so the window underneath gets neither half.
    use("Virtual-0")
    saver = h.saver()
    before = got()
    h.input.key(KEY_ENTER, 1)
    time.sleep(.4)
    held = saver.poll() is None
    h.input.key(KEY_ENTER, 0)
    code, _ = ended(saver)
    time.sleep(.5)
    check("waits for a held key to come up", held and code == 0 and got() == before)
    saver = h.saver()
    h.input.key(KEY_A, 1)
    code, took = ended(saver, 5)
    h.input.key(KEY_A, 0)
    check("a key never released still ends it", code == 0 and took < 3.5, f"{took:.2f} s")

    # One pixel of jitter is not movement.
    h.input.warp(400, 400)
    saver = h.saver()
    h.input.move(1, 1)
    code, _ = ended(saver, 1)
    check("a movement of 1 px does not end it", code is None)
    h.input.move(30, 0)
    ended(saver)

    # Preview: movement in the first second is ignored.
    h.input.warp(400, 400)
    saver = h.preview()
    h.input.move(40, 0)
    code, _ = ended(saver, .2)
    early = code is None
    time.sleep(1.2)
    h.input.move(40, 0)
    code, _ = ended(saver)
    check("preview ignores early movement, ends on later movement", early and code == 0)
    saver = h.preview()
    key(KEY_A)()
    code, _ = ended(saver)
    check("preview ends on a key at once", code == 0)

    # The pointer is hidden.
    h.input.warp(400, 400)
    saver = h.saver(WAYLAND_DEBUG="1", log="debug.log")
    h.input.move(30, 0)
    ended(saver)
    cursors = re.findall(r"wl_pointer[#@]\d+\.set_cursor\((.*?)\)", (h.work / "debug.log").read_text())
    check("the pointer is hidden", bool(cursors) and all(" nil," in c or " null" in c for c in cursors),
          "; ".join(sorted(set(cursors)))[:120])

    # Screens.
    saver = h.saver()
    h.doctor("output.Virtual-1.disable")
    code, _ = ended(saver)
    check("ends when a screen is removed", code == 0, f"exit {code}")
    saver = h.saver()
    h.doctor("output.Virtual-1.enable")
    code, _ = ended(saver)
    check("ends when a screen is added", code == 0, f"exit {code}")

    saver = h.saver()
    h.doctor("--dpms", "off")
    code, took = ended(saver, 6)
    check("ends when the screens go off", code == 0 and took < 2.5, f"exit {code}, {took:.2f} s after kscreen-doctor")
    started = time.monotonic()
    saver = h.saver(wait=0)
    code, _ = ended(saver, 6)
    took = time.monotonic() - started
    check("with the screens already off it leaves within 2 s", code == 4 and took <= 2.0,
          f"exit {code}, {took:.2f} s from start")
    state = h.doctor("--dpms", "show")
    check("and the screens stay off", state.count("off") >= 2 and ": on" not in state, " ".join(state.split())[:120])
    h.doctor("--dpms", "on")

    # Without a graphics card (this KWin draws with the processor).
    saver = h.saver(NIZHO_SAVER_ALLOW_SOFTWARE="", WAYLAND_DEBUG="1", log="nogpu.log", wait=0)
    code, _ = ended(saver, 6)
    text = (h.work / "nogpu.log").read_text()
    check("exit code 3 without a graphics card, and no window", code == 3 and "get_layer_surface" not in text,
          f"exit {code}")


def missing(*more):
    """What this computer lacks for a hidden KWin whose screens can be read back; empty when it lacks nothing."""
    lacks = [tool for tool in ("kwin_wayland", "dbus-daemon", "kscreen-doctor", "qml6", *filter(None, more)) if not shutil.which(tool)]
    if not list(Path("/dev/dri").glob("renderD*")):
        lacks.append("a graphics card, /dev/dri/renderD* (KWin takes no pictures of its screens without one)")
    return ", ".join(lacks)


def skip(what):
    """Not run here. In CI that is a failure: a test nobody runs proves nothing."""
    print("SKIP: needs " + what)
    return 1 if os.environ.get("CI") else 0


def main():
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("--bin", help="the built program; built into a temporary folder when not given")
    parser.add_argument("--keep", help="folder to save the captured screens in")
    args = parser.parse_args()
    if missing("cmake" if not args.bin else ""):
        return skip(missing("cmake" if not args.bin else ""))
    check = Checks()
    with tempfile.TemporaryDirectory(prefix="saver-") as temp:
        work = Path(temp)
        program = args.bin
        if not program:
            build = work / "build"
            for command in (["cmake", "-S", str(frames.SOURCE), "-B", str(build), "-DCMAKE_BUILD_TYPE=Release"],
                            ["cmake", "--build", str(build), "-j3"]):
                subprocess.run(command, check=True, stdout=subprocess.DEVNULL)
            program = str(build / "nizho-screen-saver-view")
        if args.keep:
            Path(args.keep).mkdir(parents=True, exist_ok=True)
        hidden = Hidden(work, str(Path(program).resolve()))
        try:
            run(hidden, check, args.keep)
        finally:
            hidden.stop()
    print("PASS" if not check.failed else f"FAIL: {check.failed}")
    return 1 if check.failed else 0


if __name__ == "__main__":
    sys.exit(main())
