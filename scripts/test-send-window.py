#!/usr/bin/env python3
"""The "Send to phone" window on its own X server and D-Bus, with a pretend network and port
helper, the real page program inside bubblewrap, and pretend phones on 127.0.0.x.

    python3 -I scripts/test-send-window.py                 # the unit tests and every case
    python3 -I scripts/test-send-window.py wrong kill      # cases whose names contain these
    python3 -I scripts/test-send-window.py --pictures DIR  # every screen as a PNG

The Quick Share way, which needs pretend phones on a pretend network, is in test-send-quick-window.py.

Nothing touches the real session: own HOME, runtime folder and bus. Needs cargo, bwrap, Xvfb,
dbus-daemon, zbarimg and, for the sleep and keyboard cases, python-gobject and libXtst.
"""
import concurrent.futures
import ctypes
import hashlib
import os
import queue
import re
import shutil
import signal
import socket
import struct
import subprocess
import sys
import tempfile
import threading
import time
import traceback
import zlib
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import nz1  # noqa: E402

ROOT = Path(__file__).resolve().parent.parent
WORKSPACE = ROOT / "nizho-shell"
TARGET = Path(os.environ.get("CARGO_TARGET_DIR") or WORKSPACE / "target")
WINDOW = TARGET / "debug" / "nizho-send"
PLAIN = TARGET / "debug" / "nizho-send-without-quick-share"
PAGE = TARGET / "debug" / "nizho-send-page"
PHONES = ("127.0.0.2", "127.0.0.3", "127.0.0.4", "127.0.0.5")
HOME_NET = "Home-5G|lo|127.0.0.1|home"

HELPER = """#!/bin/sh
echo "start $$ $*" >> '{log}'
{body}
"""
HELPERS = {
    "ok": "echo open\ncat >/dev/null\necho closed >> '{log}'",
    "refuse": "exit 2",
    "busy": "exit 3",
    "silent": "exec sleep 60",
    # As after a firewalld reload: it opened, saw that the rule is gone, and ended.
    "ends": "echo open\nsleep 3\necho closed >> '{log}'",
}

INHIBIT_SERVICE = """
import sys
from gi.repository import Gio, GLib
XML = '<node><interface name="org.freedesktop.PowerManagement.Inhibit">' \\
      '<method name="Inhibit"><arg type="s" direction="in"/><arg type="s" direction="in"/><arg type="u" direction="out"/></method>' \\
      '<method name="UnInhibit"><arg type="u" direction="in"/></method></interface></node>'
def call(connection, sender, path, interface, method, parameters, invocation):
    print(method, *parameters.unpack(), flush=True)
    invocation.return_value(GLib.Variant('(u)', (7,)) if method == 'Inhibit' else None)
bus = Gio.bus_get_sync(Gio.BusType.SESSION)
bus.register_object('/org/freedesktop/PowerManagement/Inhibit', Gio.DBusNodeInfo.new_for_xml(XML).interfaces[0], call, None, None)
Gio.bus_own_name_on_connection(bus, 'org.freedesktop.PowerManagement.Inhibit', 0, lambda *a: print('ready', flush=True), None)
GLib.MainLoop().run()
"""


def build():
    """The window twice: as in the published image, without Quick Share (PLAIN), and as in the test images."""
    env = {**os.environ, "CARGO_TARGET_DIR": str(TARGET)}
    env.setdefault("CARGO_BUILD_JOBS", "4")
    subprocess.run(["cargo", "build", "--locked", "-q", "-p", "nizho-send"],
                   cwd=WORKSPACE, env=env, check=True, stderr=subprocess.DEVNULL)
    shutil.copy2(WINDOW, PLAIN)
    subprocess.run(["cargo", "build", "--locked", "-q", "-p", "nizho-send", "-p", "nizho-send-page", "--features", "nizho-send/quick-share"],
                   cwd=WORKSPACE, env=env, check=True, stderr=subprocess.DEVNULL)


class Xvfb:
    def __init__(self, screen="1600x1200x24"):
        read, write = os.pipe()
        self.process = subprocess.Popen(["Xvfb", "-displayfd", str(write), "-screen", "0", screen, "-nolisten", "tcp"],
                                        pass_fds=[write], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
        os.close(write)
        with os.fdopen(read) as pipe:
            self.display = ":" + pipe.readline().strip()

    def close(self):
        self.process.terminate()
        self.process.wait()


def processes():
    """pid -> (parent, command line)"""
    out = {}
    for entry in Path("/proc").iterdir():
        if entry.name.isdigit():
            try:
                stat = (entry / "stat").read_text()
                cmd = (entry / "cmdline").read_bytes().replace(b"\0", b" ").decode(errors="replace").strip()
                state, parent = stat.rsplit(")", 1)[1].split()[:2]
                if state != "Z":
                    out[int(entry.name)] = (int(parent), cmd)
            except OSError:
                pass
    return out


def descendants(pid):
    everyone = processes()
    found, grown = set(), {pid}
    while grown:
        grown = {p for p, (parent, _) in everyone.items() if parent in grown} - found
        found |= grown
    return {p: everyone[p][1] for p in found}


def wait_for(what, check, timeout=10):
    end = time.monotonic() + timeout
    while True:
        got = check()
        if got:
            return got
        if time.monotonic() > end:
            raise AssertionError(f"timed out waiting for {what}")
        time.sleep(0.05)


class Desk:
    """One person's session: folders, a bus, a pretend network and helper, and the window."""

    def __init__(self, display, net=HOME_NET, helper="ok", env=None):
        self.dir = Path(tempfile.mkdtemp(prefix="nizho-send-test-"))
        for name in ("home", "run", "config"):
            (self.dir / name).mkdir(mode=0o700)
        self.net = self.dir / "net"
        self.set_net(net)
        self.log = self.dir / "helper.log"
        script = self.dir / "helper"
        script.write_text(HELPER.format(log=self.log, body=HELPERS[helper].format(log=self.log)))
        script.chmod(0o755)
        conf = self.dir / "bus.conf"
        conf.write_text('<busconfig><type>session</type><listen>unix:tmpdir=/tmp</listen><auth>EXTERNAL</auth>'
                        '<policy context="default"><allow send_destination="*"/><allow receive_sender="*"/><allow own="*"/></policy></busconfig>')
        # The bus has a runtime folder of its own too: with the session's it could touch the session's bus.
        (self.dir / "bus-run").mkdir(mode=0o700)
        self.bus = subprocess.Popen(["dbus-daemon", "--config-file", str(conf), "--nofork", "--print-address"],
                                    env={"PATH": "/usr/bin:/bin", "HOME": str(self.dir / "home"),
                                         "XDG_RUNTIME_DIR": str(self.dir / "bus-run")}, stdout=subprocess.PIPE, text=True)
        self.env = {
            "PATH": "/usr/bin:/bin", "LANG": "C.UTF-8", "HOME": str(self.dir / "home"),
            "XDG_RUNTIME_DIR": str(self.dir / "run"), "XDG_CONFIG_HOME": str(self.dir / "config"),
            "XDG_CACHE_HOME": str(self.dir / "home/.cache"), "XDG_DATA_HOME": str(self.dir / "home/.local/share"),
            "DBUS_SESSION_BUS_ADDRESS": self.bus.stdout.readline().strip(),
            "DBUS_SYSTEM_BUS_ADDRESS": "unix:path=/nonexistent",
            "DISPLAY": display, "GDK_BACKEND": "x11", "GSK_RENDERER": "cairo", "GTK_A11Y": "none",
            "NIZHO_SEND_TEST": "1", "NIZHO_SEND_NET": str(self.net), "NIZHO_SEND_HELPER": str(script),
            "NIZHO_SEND_PAGE": str(PAGE), "NIZHO_SEND_FONT": "Inter 10", **(env or {}),
        }
        self.process = None
        self.lines = queue.Queue()
        self.seen = []
        self.others = []

    def set_net(self, net):
        new = self.net.with_suffix(".new")
        new.write_text(net)
        new.replace(self.net)

    def file(self, name="lake.jpg", data=b"not really a picture\n" * 100):
        path = self.dir / name
        path.write_bytes(data)
        return path

    def start(self, path, window=WINDOW):
        self.process = subprocess.Popen([str(window), str(path)], env=self.env, stdin=subprocess.PIPE,
                                        stdout=subprocess.PIPE, stderr=open(self.dir / "stderr", "ab"), text=True)
        threading.Thread(target=self.read, args=(self.process.stdout,), daemon=True).start()
        return self

    def launch(self, path):
        """A second launch: it hands the file to the first and exits."""
        subprocess.run([str(WINDOW), str(path)], env=self.env, check=True, timeout=10, capture_output=True)

    def read(self, pipe):
        for line in pipe:
            self.lines.put(line.rstrip("\n"))

    def line(self, start, timeout=10):
        end = time.monotonic() + timeout
        while True:
            try:
                line = self.lines.get(timeout=max(0, end - time.monotonic()))
            except queue.Empty:
                errors = (self.dir / "stderr").read_text()[-1500:]
                raise AssertionError(f"no {start!r}; saw {self.seen[-6:]}\n{errors}") from None
            self.seen.append(line)
            if line.startswith(start):
                return line

    def screen(self, kind, timeout=10, **want):
        line = self.line(f"screen {kind} ", timeout)
        got = re.match(r"screen (\w+) phones=(\d+) url=(\S*) numbers=(\S*) focus=(.*)", line)
        fields = dict(zip(("kind", "phones", "url", "numbers", "focus"), got.groups()))
        for key, value in want.items():
            assert fields[key] == value, f"{kind}: {key} is {fields[key]!r}, not {value!r}"
        return fields

    def tell(self, command):
        self.process.stdin.write(command + "\n")
        self.process.stdin.flush()

    def press(self, label, settle=True):
        if settle:
            time.sleep(0.6)
        self.tell(f"press {label}")

    def texts(self):
        self.tell("texts")
        return self.line("texts ")[6:]

    def state(self):
        self.tell("state")
        return self.line("state ")

    def helper_log(self):
        return self.log.read_text().splitlines() if self.log.exists() else []

    def opened(self):
        return [line for line in self.helper_log() if line.startswith("start ")]

    def closed(self):
        return self.helper_log().count("closed")

    def programs(self):
        """The helper, the page program and its bubblewrap. GTK starts image loaders of its own,
        which are not these."""
        ours = (str(self.dir / "helper"), "/nizho-send-page", "--cap-drop ALL")
        return {pid: cmd for pid, cmd in descendants(self.process.pid).items() if any(o in cmd for o in ours)}

    def pages(self):
        return [pid for pid, cmd in descendants(self.process.pid).items() if cmd.startswith("/nizho-send-page")]

    def close(self):
        if self.process and self.process.poll() is None:
            programs = set(self.programs())
            self.process.kill()
            self.process.wait()
            # The helper writes its last line as it ends; only then can the folder go.
            wait_for("the programs to end", lambda: not programs & set(processes()), 10)
        self.bus.terminate()
        self.bus.wait()
        shutil.rmtree(self.dir, ignore_errors=True)


class Phone:
    """The phone's page, done by scripts/nz1.py: it has the key because it read the code."""

    def __init__(self, url, ip=PHONES[0]):
        host, port, key = re.match(r"http://([\d.]+):(\d+)/#(.*)", url).groups()
        self.to, self.ip, self.host = (host, int(port)), ip, f"{host}:{port}"
        self.key, self.nz, self.away = key, nz1.Phone(key), None

    def get(self, path="/"):
        s = socket.socket()
        s.bind((self.ip, 0))
        s.settimeout(10)
        s.connect(self.to)
        s.sendall(f"GET {path} HTTP/1.1\r\nHost: {self.host}\r\n\r\n".encode())
        data = bytearray()
        try:
            while chunk := s.recv(65536):
                data += chunk
        except ConnectionResetError:
            pass
        finally:
            s.close()
        head, _, body = bytes(data).partition(b"\r\n\r\n")
        return head.decode(), body

    def ask(self, kind, **what):
        salt, path = self.nz.ask({"ask": kind, **what})
        head, body = self.get(path)
        return head, self.nz.answer(salt, kind, body)

    def hello(self):
        """Open the page. Returns why it was turned away, or None."""
        self.nz = nz1.Phone(self.key)
        head, body = self.get(self.nz.hello_path())
        assert head.startswith("HTTP/1.1 200"), head
        self.away = self.nz.take(body)
        return self.away

    def open(self):
        assert self.hello() is None, self.away
        return self.ask("state", have="")[1]["number"]

    def state(self):
        return self.ask("state", have="")[1]

    def file_path(self):
        return self.nz.ask({"ask": "file", "file": 0})

    def fetch(self, what="file", size=None):
        salt, path = self.nz.ask({"ask": what, "file": 0})
        head, body = self.get(path)
        if not head.startswith("HTTP/1.1 200"):
            return head, self.nz.answer(salt, what, body)
        if size is None:
            size = len(body) - 16 - 16 * max(1, -(-(len(body) - 16) // (65536 + 16)))
        return head, (self.nz.open_stream(salt, what, 0, size, body), body[:16].hex())

    def download(self, result="arrived"):
        got = self.fetch()[1]
        if isinstance(got, dict):  # refused: the sealed reason
            return got
        plain, attempt = got
        self.ask("result", file=0, attempt=attempt, result=result)
        return plain


def scanned(desk, path=None):
    """Start the window and return the address it shows."""
    desk.start(path or desk.file())
    desk.screen("Waiting")
    return desk.seen[-1].split(" url=")[1].split()[0]


# ---------------------------------------------------------------- the cases

def case_download(x):
    """A real download through the real page program, the code read back, and what the page got."""
    desk = Desk(x)
    try:
        service = subprocess.Popen([sys.executable, "-I", "-c", INHIBIT_SERVICE], env=desk.env, stdout=subprocess.PIPE, text=True)
        desk.others.append(service)
        assert service.stdout.readline().strip() == "ready"
        calls = queue.Queue()
        threading.Thread(target=lambda: [calls.put(line.strip()) for line in service.stdout], daemon=True).start()
        data = os.urandom(3 * 1024 * 1024)
        name = "படகுகள் " + "a very long name " * 8 + "lake.jpg"
        desk.start(desk.file(name, data))
        desk.screen("Starting")
        waiting = desk.screen("Waiting", phones="0")
        assert waiting["focus"] == "Send to phone", waiting
        url = waiting["url"]
        assert re.fullmatch(r"http://127\.0\.0\.1:\d+/#[2-9a-hjkmnp-z]{20}", url), url
        port = int(url.split(":")[2].split("/")[0])
        assert url.split("/#")[0] in desk.texts() and "Key: " + " ".join(re.findall(".{5}", url.split("#")[1])) in desk.texts(), desk.texts()
        assert 32768 <= port <= 60999
        assert desk.opened()[0].split()[2:] == ["lo", "127.0.0.1", str(port)], desk.opened()

        def drawn():  # The screen is announced before its first frame.
            desk.tell("shot " + str(desk.dir / "shot.png"))
            return desk.line("shot ").startswith("shot Some(true)")
        wait_for("the picture of the code", drawn)
        read = subprocess.run(["zbarimg", "--raw", "-q", str(desk.dir / "shot.png")], capture_output=True, text=True)
        assert read.stdout.strip() == url, (read.stdout, url)
        # The network is not named here: beside "Other ways" there is room for three short lines.
        assert "Someone on this network who alters the connection could read or change the file." in desk.texts()

        page, = desk.pages()
        fds = {int(fd.name): os.readlink(fd) for fd in Path(f"/proc/{page}/fd").iterdir()}
        assert fds.pop(0) == "/dev/null" and fds.pop(1) == "/dev/null"
        fds.pop(2)
        sockets = [t for t in fds.values() if t.startswith("socket:")]
        others = [t for t in fds.values() if not t.startswith("socket:")]
        assert len(sockets) == 2 and others == [str(desk.dir / name)], fds

        phone = Phone(url)
        number = phone.open()
        choose = desk.screen("Choose", phones="1", focus="Don't send")
        assert str(number) in choose["numbers"].split(",")
        desk.press(str(number), settle=False)
        assert "Choose " in desk.state(), "a press in the first half second is ignored"
        desk.press(str(number))
        desk.screen("TapDownload")
        assert calls.empty(), "sleep is not held off before anything is sent"
        time.sleep(0.6)
        got = phone.download()
        assert hashlib.sha256(got).digest() == hashlib.sha256(data).digest(), len(got)
        desk.screen("Sent", focus="Done")
        assert "3.0 of 3.0 MiB" in desk.texts()
        # Held while sending only; a fast download may be over before the answer to Inhibit.
        seen = []
        while not calls.empty() or (seen and len(seen) < 2):
            seen.append(calls.get(timeout=3))
        assert not seen or seen == ["Inhibit org.nizho.send Send to phone", "UnInhibit 7"], seen
        desk.press("Done")
        desk.process.wait(20)
        assert desk.closed() == 1, desk.helper_log()
    finally:
        for other in desk.others:
            other.kill()
            other.wait()
        desk.close()


def png(width, height, note):
    """A grey PNG with a text note in it."""
    def chunk(kind, data):
        return struct.pack(">I", len(data)) + kind + data + struct.pack(">I", zlib.crc32(kind + data))
    rows = b"".join(b"\0" + b"\x80" * width for _ in range(height))
    return (b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", struct.pack(">IIBBBBB", width, height, 8, 0, 0, 0, 0))
            + chunk(b"tEXt", b"Comment\0" + note) + chunk(b"IDAT", zlib.compress(rows)) + chunk(b"IEND", b""))


def jpeg_size(data):
    at = 2
    while at < len(data):
        length = int.from_bytes(data[at + 2:at + 4], "big")
        if data[at + 1] in (0xc0, 0xc2):
            return int.from_bytes(data[at + 7:at + 9], "big"), int.from_bytes(data[at + 5:at + 7], "big")
        at += 2 + length
    return None


def case_preview(x):
    """The phone gets a square JPEG without the file's notes, from a descriptor in memory."""
    desk = Desk(x)
    try:
        url = scanned(desk, desk.file("wide.png", png(900, 300, b"taken-at-home")))
        page, = desk.pages()
        others = sorted(os.readlink(fd) for fd in Path(f"/proc/{page}/fd").iterdir()
                        if int(fd.name) > 2 and not os.readlink(fd).startswith("socket:"))
        assert len(others) == 2, (others, (desk.dir / "stderr").read_text()[-800:])
        assert others[0] == "/memfd:nizho-send-preview (deleted)" and others[1].endswith("wide.png"), others
        phone = Phone(url)
        number = phone.open()
        assert phone.fetch("preview")[1] == {"state": "number", "number": number}
        desk.screen("Choose")
        desk.press(str(number))
        desk.screen("TapDownload")
        assert phone.state()["files"][0]["preview"] == "image/jpeg"
        head, (body, _) = phone.fetch("preview")
        assert body.startswith(b"\xff\xd8"), head
        assert jpeg_size(body) == (300, 300), jpeg_size(body)
        assert len(body) <= 512 * 1024 and b"taken-at-home" not in body and b"Exif" not in body
    finally:
        desk.close()


def case_sleep(x):
    """Sleep is held off while bytes are going, and let go when the person stops."""
    desk = Desk(x)
    try:
        service = subprocess.Popen([sys.executable, "-I", "-c", INHIBIT_SERVICE], env=desk.env, stdout=subprocess.PIPE, text=True)
        desk.others.append(service)
        assert service.stdout.readline().strip() == "ready"
        big = desk.dir / "big.bin"
        with open(big, "wb") as out:
            out.truncate(256 * 1024 * 1024)
        url = scanned(desk, big)
        phone = Phone(url)
        desk_number = phone.open()
        desk.screen("Choose")
        desk.press(str(desk_number))
        desk.screen("TapDownload")
        s = socket.socket()
        s.setsockopt(socket.SOL_SOCKET, socket.SO_RCVBUF, 65536)
        s.bind((phone.ip, 0))
        s.connect(phone.to)
        s.sendall(f"GET {phone.file_path()[1]} HTTP/1.1\r\nHost: {phone.host}\r\n\r\n".encode())
        s.recv(4096)
        desk.screen("Sending")
        assert service.stdout.readline().strip() == "Inhibit org.nizho.send Send to phone"
        # The connection drops: still Sending, with the advice.
        s.setsockopt(socket.SOL_SOCKET, socket.SO_LINGER, (1).to_bytes(4, "little") + bytes(4))
        s.close()
        wait_for("the advice", lambda: "Check that the phone is still on it" in desk.texts())
        assert "Sending " in desk.state()
        desk.press("Stop")
        assert service.stdout.readline().strip() == "UnInhibit 7"
        wait_for("the window to hide", lambda: "visible=false" in desk.state())
    finally:
        for other in desk.others:
            other.kill()
            other.wait()
        desk.close()


def case_busy(x):
    """The window tells the session while a code is up; the screen saver reads it. It stops when the person stops."""
    desk = Desk(x)
    try:
        def busy():
            asked = subprocess.run(["gdbus", "call", "--session", "-d", "org.nizho.send", "-o", "/org/nizho/send",
                                    "-m", "org.freedesktop.DBus.Properties.Get", "org.gtk.Application", "Busy"],
                                   env=desk.env, capture_output=True, text=True, timeout=10)
            return asked.stdout.strip()
        scanned(desk)
        assert busy() == "(<true>,)", busy()
        desk.press("Stop")
        wait_for("the window to say it is no longer busy", lambda: busy() != "(<true>,)")
    finally:
        desk.close()


def case_phones(x):
    """A second and a third phone; a fourth is turned away."""
    desk = Desk(x)
    try:
        url = scanned(desk)
        phones = [Phone(url, ip) for ip in PHONES]
        first = phones[0].open()
        desk.screen("Choose", phones="1", focus="Don't send")
        assert "Your phone?" in desk.texts() and "The code was opened once" in desk.texts()
        second = phones[1].open()
        desk.screen("Choose", phones="2", focus="Don't send")
        assert "Which phone?" in desk.texts() and "The code was opened twice" in desk.texts()
        third = phones[2].open()
        desk.screen("Choose", phones="3", focus="Don't send")
        assert "The code was opened three times" in desk.texts()
        assert len({first, second, third}) == 3
        assert phones[3].hello() == "busy"
        desk.press(str(second))
        desk.screen("TapDownload")
        assert phones[0].state() == {"state": "gone", "why": "not_chosen"}
        assert phones[1].download().startswith(b"not really")
        desk.screen("Sent")
    finally:
        desk.close()


def case_wrong_number(x):
    """A number no phone shows stops the code; Make a new code starts over after the port closed."""
    desk = Desk(x)
    try:
        url = scanned(desk)
        number = Phone(url).open()
        numbers = desk.screen("Choose")["numbers"].split(",")
        wrong = next(n for n in numbers if int(n) != number)
        desk.press(wrong)
        desk.screen("WrongNumber", focus="Make a new code")
        assert f"You chose {wrong}" in desk.texts() and "0 of 2.1 KiB sent" in desk.texts(), desk.texts()
        desk.press("Make a new code")
        again = desk.screen("Waiting")
        assert again["url"] != url
        log = desk.helper_log()
        assert [line.split()[0] for line in log] == ["start", "closed", "start"], log
    finally:
        desk.close()


def case_stop(x):
    """Stop hides the window at once; page and port stay 15 seconds, then everything exits."""
    desk = Desk(x)
    try:
        url = scanned(desk)
        phone = Phone(url)
        desk.press("Stop")
        wait_for("the window to hide", lambda: "visible=false" in desk.state(), 3)
        stopped = time.monotonic()
        assert desk.pages() and desk.closed() == 0, desk.helper_log()
        assert phone.hello() == "stopped"
        desk.process.wait(25)
        took = time.monotonic() - stopped
        assert 13 < took < 20 and desk.closed() == 1, (took, desk.helper_log())
    finally:
        desk.close()


def case_close_then_launch(x):
    """A launch during those 15 seconds starts fresh."""
    desk = Desk(x)
    try:
        url = scanned(desk)
        desk.tell("close")
        wait_for("the window to hide", lambda: "visible=false" in desk.state(), 3)
        desk.launch(desk.file("other.jpg"))
        again = desk.screen("Waiting")
        assert again["url"] != url and "visible=true" in desk.state()
        assert [line.split()[0] for line in desk.helper_log()] == ["start", "closed", "start"], desk.helper_log()
        assert "other.jpg" in desk.texts() and len(desk.pages()) == 1
        desk.press("Stop")
        desk.process.wait(25)
        assert desk.closed() == 2
    finally:
        desk.close()


def case_second_launch(x):
    """A second launch replaces a file nobody opened; after a phone did, it only raises the window."""
    desk = Desk(x)
    try:
        url = scanned(desk)
        desk.launch(desk.file("second.jpg"))
        again = desk.screen("Waiting")
        assert again["url"] != url and "second.jpg" in desk.texts()
        Phone(again["url"]).open()
        desk.screen("Choose")
        desk.launch(desk.file("third.jpg"))
        time.sleep(1)
        assert "second.jpg" in desk.texts() and "third.jpg" not in desk.texts()
        assert len(desk.opened()) == 2 and len(desk.pages()) == 1
    finally:
        desk.close()


def case_kill(x):
    """kill -9 of the window ends the page program and the helper's stdin."""
    desk = Desk(x)
    try:
        url = scanned(desk)
        children = wait_for("the page", lambda: desk.pages() and descendants(desk.process.pid))
        os.kill(desk.process.pid, signal.SIGKILL)
        desk.process.wait()
        wait_for("the helper's stdin to end", lambda: desk.closed() == 1, 5)
        wait_for("every child to end", lambda: not set(children) & set(processes()), 5)
        try:
            Phone(url).get()
            raise AssertionError("the port still answers")
        except ConnectionRefusedError:
            pass
    finally:
        desk.close()


def port_failed(x, helper="ok", env=None):
    desk = Desk(x, helper=helper, env=env)
    try:
        desk.start(desk.file())
        desk.screen("PortFailed", 25, focus="Make a new code")
        assert "This computer couldn't open a connection for the phone. Nothing was sent." in desk.texts()
        port = int(desk.opened()[0].split()[-1])
        wait_for("nothing left running", lambda: not desk.programs(), 8)
        with socket.socket() as s:
            assert s.connect_ex(("127.0.0.1", port)) != 0, "still listening"
    finally:
        desk.close()


def case_helper_refuses(x):
    port_failed(x, "refuse")


def case_helper_busy(x):
    port_failed(x, "busy")


def case_helper_silent(x):
    port_failed(x, "silent", {"NIZHO_SEND_HELPER_WAIT_MS": "1500"})


def case_page_does_not_start(x):
    port_failed(x, env={"NIZHO_SEND_PAGE": "/usr/bin/false"})


def refused(url):
    host, port = re.match(r"http://([\d.]+):(\d+)/", url).groups()
    with socket.socket() as s:
        return s.connect_ex((host, int(port))) != 0


def case_network_changes(x):
    """Another network, or the same one with another address: the code ends and the port closes."""
    for other in ("Cafe|lo|127.0.0.1|open", "Home-5G|lo|127.0.0.9|home"):
        desk = Desk(x)
        try:
            url = scanned(desk)
            time.sleep(4)
            assert "Waiting " in desk.state(), "one look at the same network changes nothing"
            desk.set_net(other)
            desk.screen("PortFailed", 10, focus="Make a new code")
            assert "The network connection changed, so the code stopped. Nothing was sent." in desk.texts()
            assert "Home-5G | Connection changed" in desk.texts()
            wait_for("the port to close", lambda: desk.closed() == 1 and refused(url), 5)
        finally:
            desk.close()


def case_helper_ends(x):
    """The helper closes the port by itself: no code is left on the screen."""
    desk = Desk(x, helper="ends")
    try:
        url = scanned(desk)
        desk.screen("PortFailed", 10, focus="Make a new code")
        assert "This computer stopped offering the file because of a problem. Nothing was sent." in desk.texts()
        wait_for("the page to end", lambda: not desk.programs() and refused(url), 5)
    finally:
        desk.close()


def case_wifi_without_a_password(x):
    """The keyboard starts on the way out, not on sending; the row that cannot be chosen is no button."""
    desk = Desk(x, net="Cafe|lo|127.0.0.1|open")
    try:
        desk.start(desk.file())
        desk.screen("NotHome", focus="Choose another network")
        assert "This is my home network | Can't be marked: it has no password" in desk.texts()
        desk.tell("press This is my home network")
        desk.line("no button This is my home network")
        time.sleep(0.5)
        assert not desk.opened() and not desk.pages()
        desk.set_net(HOME_NET)
        desk.screen("Waiting")
    finally:
        desk.close()


def case_bad_files(x):
    """A folder, a FIFO and an unreadable file start nothing and do not hang."""
    for kind in ("folder", "fifo", "unreadable"):
        desk = Desk(x)
        try:
            path = desk.dir / kind
            if kind == "folder":
                path.mkdir()
            elif kind == "fifo":
                os.mkfifo(path)
            else:
                path.write_bytes(b"x")
                path.chmod(0)
            desk.start(path)
            desk.screen("Unreadable", focus="Make a new code")
            assert "This computer couldn't read the file. Nothing was sent." in desk.texts()
            time.sleep(0.3)
            assert not desk.opened() and not desk.programs()
            assert str(path) not in (desk.dir / "stderr").read_text(), "the log names the file"
            desk.press("Close")
            desk.process.wait(5)
        finally:
            desk.close()


def case_too_big(x):
    """A file over 500 MiB is not offered at all, on a home network or another: no port, no page, no code."""
    for net in (HOME_NET, "Campus-WiFi|lo|127.0.0.1|away"):
        desk = Desk(x, net=net)
        try:
            path = desk.dir / "holiday.mkv"
            with open(path, "wb") as out:
                out.truncate(500 * 1024 * 1024 + 1)
            desk.start(path)
            got = desk.screen("TooBig", focus="Close")
            assert got["url"] in ("", "-", "None"), got
            assert "The code works for files up to 500 MiB. Here are two other ways." in desk.texts(), desk.texts()
            time.sleep(0.5)
            assert not desk.opened() and not desk.programs()
            desk.press("Close")
            desk.process.wait(5)
        finally:
            desk.close()


def case_changed_file(x):
    desk = Desk(x)
    try:
        path = desk.file()
        url = scanned(desk, path)
        phone = Phone(url)
        number = phone.open()
        desk.screen("Choose")
        desk.press(str(number))
        desk.screen("TapDownload")
        with open(path, "ab") as f:
            f.write(b"more")
        phone.download()
        desk.screen("Changed", focus="Make a new code")
        assert "The file changed after you chose it. Nothing was sent." in desk.texts()
    finally:
        desk.close()


def case_time_runs_out(x):
    desk = Desk(x, env={"NIZHO_SEND_SECONDS": "3"})
    try:
        scanned(desk)
        desk.screen("TimeOut", focus="Make a new code")
        assert "Not sent" in desk.texts()
    finally:
        desk.close()


def case_without_quick_share(x):
    """Built as for the published image: no choice of ways, whatever a test image wrote down before."""
    crate = b"nizho_send_quick"
    assert crate in WINDOW.read_bytes() and crate not in PLAIN.read_bytes()
    desk = Desk(x)
    try:
        choice = desk.dir / "config/nizho/phone-transfer"
        choice.parent.mkdir()
        choice.write_text("quick-share\n")
        desk.start(desk.file(), PLAIN)
        assert desk.screen("Waiting")["url"].startswith("http://127.0.0.1:")
        texts = desk.texts()
        assert "Other ways" not in texts and "Quick Share" not in texts, texts
        assert "Someone on Home-5G who alters the connection could read or change the file." in texts
        desk.tell("press Other ways")
        desk.line("no button Other ways")
        assert all("224.0.0.251" not in line for line in desk.opened())
        assert choice.read_text() == "quick-share\n"
    finally:
        desk.close()


def case_not_home(x):
    """Nothing is opened until the person chooses."""
    for choice in ("Send on Campus-WiFi", "This is my home network"):
        desk = Desk(x, net="Campus-WiFi|lo|127.0.0.1|away")
        try:
            desk.start(desk.file())
            desk.screen("NotHome", focus="Send on Campus-WiFi")
            assert "You choose your phone first" in desk.texts()
            assert "Someone on Campus-WiFi who alters the connection could read or change the file." in desk.texts()
            time.sleep(0.5)
            assert not desk.opened() and not desk.pages(), "no port, no page and no code before the choice"
            desk.press(choice)
            desk.screen("Waiting")
            assert ("|home" in desk.net.read_text()) == (choice == "This is my home network")
        finally:
            desk.close()


def case_mark_home_fails(x):
    """The helper's answer decides, not what is read while it runs."""
    desk = Desk(x, net="Campus-WiFi|lo|127.0.0.1|away")
    try:
        mark = desk.dir / "mark"
        mark.write_text("1 3000")
        desk.start(desk.file())
        desk.screen("NotHome")
        desk.press("This is my home network")
        desk.set_net("Campus-WiFi|lo|127.0.0.1|home")  # half done: the zone is set, the helper still runs
        time.sleep(2.2)  # one look at the network
        assert "NotHome " in desk.state() and not desk.opened()
        desk.set_net("Campus-WiFi|lo|127.0.0.1|away")  # and it put it back
        wait_for("the failure", lambda: "Couldn't mark it as home. Try again" in desk.texts(), 5)
        assert not desk.opened()
        mark.write_text("0 0")
        desk.press("This is my home network", settle=False)
        desk.screen("Waiting")
    finally:
        desk.close()


def case_launch_without_a_file_after_close(x):
    """In the 15 seconds after the window closed, the launcher entry asks for a file again."""
    desk = Desk(x)
    try:
        scanned(desk)
        desk.tell("close")
        wait_for("the window to hide", lambda: "visible=false" in desk.state(), 3)
        subprocess.run([str(WINDOW)], env=desk.env, check=True, timeout=10, capture_output=True)
        desk.line("asking", 5)
        # The page's 15 seconds end with the dialog still open: the program stays.
        time.sleep(17)
        assert desk.process.poll() is None, "ended under the dialog"
        assert desk.closed() == 1, desk.helper_log()
    finally:
        desk.close()


def case_offline(x):
    desk = Desk(x, net="offline")
    try:
        desk.start(desk.file())
        desk.screen("Offline", focus="Choose a Wi-Fi network")
        desk.set_net(HOME_NET)
        desk.screen("Waiting")
    finally:
        desk.close()


def case_launcher_and_menu_names(_):
    """The launcher shows the app as Phone Transfer; the right-click menu says Send to phone."""
    launcher = (ROOT / "desktop/desktop-files/org.nizho.send.desktop").read_text().splitlines()
    for line in ("Name=Phone Transfer", "Comment=Send a file from this computer to a phone nearby",
                 "Keywords=send;phone;share;transfer;", "Exec=nizho-send",
                 "X-KDE-Shortcuts=Meta+Alt+T"):
        assert line in launcher, (line, launcher)
    menu = (ROOT / "desktop/servicemenus/nizho-send-phone.desktop").read_text().splitlines()
    assert "Name=Send to phone" in menu, menu


def case_the_window_grows_with_the_desktops_font(x):
    """The width follows the font's size as well as the dots per inch; the texts inside do too."""
    for env, wanted in (({}, "680x392"), ({"NIZHO_SEND_FONT": "Inter 15"}, "1020x480"), ({"NIZHO_SEND_DPI": "144"}, "1020x480")):
        desk = Desk(x, net="offline", env=env)
        try:
            desk.start(desk.file())
            time.sleep(1.5)
            desk.tell("fit")
            got = desk.line("fit ").split()[1]
            # With no compositor GTK draws a frame inside the window, 5 each way.
            assert [abs(int(a) - int(b)) <= 10 for a, b in zip(got.split("x"), wanted.split("x"))] == [True, True], (env, got)
        finally:
            desk.close()


def case_no_scrollbar(x):
    """At the window's normal size, 680 by 392, no screen is taller than the window."""
    def one(pose, look, name):
        # 5 more each way: with no compositor GTK draws a frame inside the window.
        desk = Desk(x, net="offline", env={"NIZHO_SEND_SCREEN": pose, "NIZHO_LOOK": look,
                                          "NIZHO_SEND_WINDOW": "690x402", "NIZHO_SEND_SIZE": "632730"})
        try:
            desk.start(desk.file(name))
            time.sleep(2.5)  # The screen is put up 1.2 s after the start.
            desk.tell("fit")
            got = desk.line("fit ")
            _, room, tall = got.split()
            assert room == "680x392" and float(tall) <= 392, f"{pose} {look} {name}: {got}"
        finally:
            desk.close()

    poses = SCREENS + ("mark-failed", "died", "changed-nothing", "unreadable-part")
    jobs = [(pose, look, "lake.jpg") for pose in poses for look in ("light", "dark")]
    jobs += [(pose, "light", "a very long name " * 8 + "lake.jpg") for pose in ("waiting", "choose", "tap", "sending")]
    with concurrent.futures.ThreadPoolExecutor(3) as pool:
        list(pool.map(lambda job: one(*job), jobs))


class Keys:
    """Real key presses, through the XTEST extension."""

    def __init__(self, display):
        self.x = ctypes.CDLL("libX11.so.6")
        self.t = ctypes.CDLL("libXtst.so.6")
        self.x.XOpenDisplay.restype = ctypes.c_void_p
        self.x.XStringToKeysym.restype = ctypes.c_ulong
        self.x.XKeysymToKeycode.argtypes = [ctypes.c_void_p, ctypes.c_ulong]
        self.x.XFlush.argtypes = self.x.XCloseDisplay.argtypes = [ctypes.c_void_p]
        self.t.XTestFakeKeyEvent.argtypes = [ctypes.c_void_p, ctypes.c_uint, ctypes.c_int, ctypes.c_ulong]
        self.t.XTestFakeMotionEvent.argtypes = [ctypes.c_void_p, ctypes.c_int, ctypes.c_int, ctypes.c_int, ctypes.c_ulong]
        self.d = self.x.XOpenDisplay(display.encode())

    def press(self, name):
        code = self.x.XKeysymToKeycode(self.d, self.x.XStringToKeysym(name.encode()))
        self.t.XTestFakeKeyEvent(self.d, code, 1, 0)
        self.t.XTestFakeKeyEvent(self.d, code, 0, 0)
        self.x.XFlush(self.d)
        time.sleep(0.2)

    def over(self, x, y):
        self.t.XTestFakeMotionEvent(self.d, 0, x, y, 0)
        self.x.XFlush(self.d)
        time.sleep(0.2)

    def close(self):
        self.x.XCloseDisplay(self.d)


def case_keyboard(_):
    """Its own X server, since the keyboard is one for all windows on it."""
    server = Xvfb("800x600x24")
    desk = Desk(server.display)
    keys = Keys(server.display)
    try:
        url = scanned(desk)
        keys.over(100, 100)
        keys.press("Escape")
        assert "Waiting visible=true" in desk.state(), "Escape does not close a live code"
        number = Phone(url).open()
        desk.screen("Choose", focus="Don't send")
        keys.press("Escape")
        assert "Choose visible=true" in desk.state()
        keys.press("Tab")
        assert "focus=Don't send" not in desk.state(), "Tab moves on"
        time.sleep(0.6)
        for _ in range(8):
            if desk.state().endswith(f"focus={number}"):
                break
            keys.press("Tab")
        keys.press("Return")
        desk.screen("TapDownload", focus="Tap Download")
    finally:
        keys.close()
        desk.close()
        server.close()


def case_the_keyboard_ring_stays(_):
    """GTK alone takes it away after three seconds, and Return would then press an item nobody can see."""
    server = Xvfb("800x600x24")
    desk = Desk(server.display, net="Campus-WiFi|lo|127.0.0.1|away")
    keys = Keys(server.display)

    def ring():
        desk.tell("ring")
        return desk.line("ring=")

    try:
        keys.over(100, 100)
        desk.start(desk.file())
        desk.screen("NotHome", focus="Send on Campus-WiFi")
        time.sleep(4.5)
        assert ring() == "ring=true focus=Send on Campus-WiFi"
        keys.press("Tab")
        assert ring() == "ring=true focus=This is my home network"
        keys.press("a")
        time.sleep(4.5)
        assert ring() == "ring=true focus=This is my home network"
    finally:
        keys.close()
        desk.close()
        server.close()


CASES = {name[5:]: value for name, value in globals().items() if name.startswith("case_")}


# ---------------------------------------------------------------- pictures

SCREENS = ("not-home", "not-home-open", "not-home-shared", "not-home-shared-hidden", "not-home-wep", "not-home-open-or-wep", "not-home-shared-cable", "offline", "starting", "waiting", "choose", "which", "tap", "sending", "broken-sending", "sent",
           "wrong", "timeout", "not-finished", "changed", "unreadable", "port-failed", "too-big",
           *("quick-" + name for name in ("starting", "waiting", "quiet", "found", "choose", "accepted", "tap", "sending", "confirming", "sent",
                                          "wrong", "timeout", "not-finished", "declined", "no-room", "unreached", "two", "port-failed")))
SIZES = {"680": (680, 392), "400": (400, 800), "683x384": (683, 384)}


def picture(out, screen, look, size, path, tag="", env=None):
    """One screen, saved by the window itself (NIZHO_SHOT) on an X server of that size."""
    width, height = SIZES[size]
    server = Xvfb(f"{width + 10}x{height + 10}x24")
    target = out / f"{screen}-{look}-{size}{tag}.png"
    desk = Desk(server.display, net="offline", env={
        "NIZHO_SEND_SCREEN": screen, "NIZHO_LOOK": look, "NIZHO_SHOT": str(target), "NIZHO_SHOT_MS": "3200",
        "NIZHO_SEND_TEST": "", **(env or {})})
    try:
        # Without a window manager the window keeps its own size; ask for the screen's.
        # 5 more each way: with no compositor GTK draws a frame inside the window.
        desk.env["NIZHO_SEND_WINDOW"] = f"{width + 10}x{height + 10}"
        desk.start(path)
        desk.process.wait(30)
        assert target.exists(), (desk.dir / "stderr").read_text()
    finally:
        desk.close()
        server.close()


def pictures(out):
    out.mkdir(parents=True, exist_ok=True)
    work = Path(tempfile.mkdtemp(prefix="nizho-send-pictures-"))
    assets = Path.home() / "nizho-os/design-sources/send-to-phone/assets"
    lake, kite = work / "lake.jpg", work / "kite.mp4"
    shutil.copy(assets / "lake-sq.jpg", lake)
    with open(kite, "wb") as f:
        f.truncate(225024410)
    long = work / ("Holiday photos from the lake district, the last evening before we drove home "
                   "- படகுகள் - final copy (2).jpg")
    shutil.copy(assets / "lake-sq.jpg", long)
    jobs = []
    for screen in SCREENS:
        movie = screen.removeprefix("quick-") in ("sending", "broken-sending", "not-finished", "changed")
        path = kite if movie else lake
        env = {} if movie else {"NIZHO_SEND_SIZE": "632730"}
        if screen == "unreadable":
            path, env = work / "missing.jpg", {}
        for look in ("light", "dark"):
            for size in SIZES:
                jobs.append((out, screen, look, size, path, "", env))
    for screen in ("waiting", "choose", "sending"):
        for size in SIZES:
            jobs.append((out, screen, "light", size, long, "-long", {}))
        jobs.append((out, screen, "light", "683x384", lake, "-text200", {"NIZHO_SEND_DPI": "192"}))
        jobs.append((out, screen, "light", "683x384", lake, "-font20", {"NIZHO_SEND_FONT": "Inter 20"}))
    with concurrent.futures.ThreadPoolExecutor(6) as pool:
        for done in concurrent.futures.as_completed([pool.submit(picture, *job) for job in jobs]):
            done.result()
    shutil.rmtree(work)
    print(f"{len(jobs)} pictures in {out}")


def main():
    args = sys.argv[1:]
    bus = Path(f"/run/user/{os.getuid()}/bus")
    had_bus = bus.exists()
    build()
    if args[:1] == ["--pictures"]:
        pictures(Path(args[1]))
        assert bus.exists() == had_bus
        return
    failed = 0
    if not args:
        env = {**os.environ, "CARGO_TARGET_DIR": str(TARGET)}
        for features in ([], ["--features", "quick-share"]):
            failed += subprocess.run(["cargo", "test", "--locked", "-q", "-p", "nizho-send", *features], cwd=WORKSPACE, env=env).returncode != 0
    wanted = {n: c for n, c in CASES.items() if not args or any(a in n for a in args)}
    server = Xvfb()
    try:
        with concurrent.futures.ThreadPoolExecutor(6) as pool:
            running = {pool.submit(case, server.display): name for name, case in wanted.items()}
            for done in concurrent.futures.as_completed(running):
                error = done.exception()
                print(f"{'FAIL' if error else 'ok  '} {running[done]}", flush=True)
                if error:
                    failed += 1
                    traceback.print_exception(error)
    finally:
        server.close()
    assert bus.exists() == had_bus, f"{bus} changed"
    print(f"{len(wanted)} window cases, {failed} failed; {bus} present before and after: {had_bus}")
    sys.exit(1 if failed else 0)


if __name__ == "__main__":
    main()
