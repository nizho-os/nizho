#!/usr/bin/env python3
"""nizho-send-page against pretend phones on 127.0.0.x and a pretend window on a socketpair.

    python3 -I scripts/test-send-page.py

Builds the debug program (which the tests may start in the open) and the release program (which
they start inside bubblewrap, as the window will). Needs cargo, bwrap and the Python package
`cryptography` (the phone's side of the encryption is scripts/nz1.py).
"""
import concurrent.futures
import json
import os
import re
import select
import shutil
import socket
import struct
import subprocess
import sys
import tempfile
import time
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import nz1  # noqa: E402

ROOT = Path(__file__).resolve().parent.parent
WORKSPACE = ROOT / "nizho-shell"
TARGET = Path(os.environ.get("CARGO_TARGET_DIR") or WORKSPACE / "target")
PAGE_JS = ROOT / "nizho-shell/nizho-send-page/web/page.js"
DEBUG = TARGET / "debug" / "nizho-send-page"
RELEASE = TARGET / "release" / "nizho-send-page"
PHONE, OTHER, THIRD, FOURTH = "127.0.0.2", "127.0.0.3", "127.0.0.4", "127.0.0.5"
LIMIT = 500 << 20  # the window gives the program its own number (screen::LIMIT); the tests give this one
BIG = 64 * 1024 * 1024  # more than the socket buffers hold, so a download can be interrupted


def setUpModule():
    env = {**os.environ, "CARGO_TARGET_DIR": str(TARGET)}
    env.setdefault("CARGO_BUILD_JOBS", "4")
    for profile in ([], ["--release"]):
        subprocess.run(["cargo", "build", "--locked", "-q", "-p", "nizho-send-page", *profile],
                       cwd=WORKSPACE, env=env, check=True)


def bwrap(binary):
    """The command at the top of main.rs, with the built program bound in place of /usr/libexec."""
    return ["bwrap", "--unshare-all", "--die-with-parent", "--new-session", "--clearenv", "--cap-drop", "ALL",
            "--ro-bind", "/usr", "/usr", "--symlink", "usr/lib", "/lib", "--symlink", "usr/lib64", "/lib64",
            "--ro-bind", str(binary), "/nizho-send-page", "--", "/nizho-send-page"]


class Sock(socket.socket):
    """A socket that can carry a note."""
    salt = None


class Reply:
    def __init__(self, raw):
        head, _, self.body = raw.partition(b"\r\n\r\n")
        lines = head.decode("utf-8").split("\r\n") if head else [""]
        self.head = head
        self.raw = raw
        self.status = int(lines[0].split()[1]) if raw else 0
        self.headers = {k.lower(): v.strip() for k, _, v in (line.partition(":") for line in lines[1:])}

    @property
    def text(self):
        return self.body.decode("utf-8")


class Page:
    """One running page program."""

    def __init__(self, files, seconds=600, test=None, command=None, preview=None, limit=None):
        self.dir = tempfile.TemporaryDirectory(prefix="nizho-send-page-test-")
        self.listener = socket.socket()
        self.listener.bind(("127.0.0.1", 0))
        self.listener.listen(64)
        self.port = self.listener.getsockname()[1]
        self.host = f"127.0.0.1:{self.port}"
        self.control, theirs = socket.socketpair()
        self.paths, fds, entries = [], [], []
        for i, f in enumerate(files):
            path = Path(f.get("path") or Path(self.dir.name) / str(i))
            if "path" not in f:
                with open(path, "wb") as out:
                    if isinstance(f["data"], int):
                        out.truncate(f["data"])
                    else:
                        out.write(f["data"])
            fd = os.open(path, os.O_RDONLY)
            fds.append(fd)
            self.paths.append(path)
            entries.append({"fd": fd, "name": f["name"], "type": f.get("type", "JPEG image"),
                            "mime": f.get("mime", "image/jpeg"), "size": path.stat().st_size})
        if preview:
            path = Path(self.dir.name) / "preview"
            path.write_bytes(preview)
            fds.append(os.open(path, os.O_RDONLY))
            entries[0]["preview"] = fds[-1]
        command = command or [str(DEBUG), "--open-for-tests"]
        self.process = subprocess.Popen([*command, str(theirs.fileno())], stderr=subprocess.PIPE,
                                        pass_fds=[theirs.fileno(), self.listener.fileno(), *fds])
        theirs.close()
        for fd in fds:
            os.close(fd)
        self.buffer = b""
        self.seen = []
        self.wire = []
        self.tell(listen=self.listener.fileno(), seconds=seconds, files=entries,
                  test={"linger_ms": 20000, **(test or {})}, limit=limit or LIMIT)
        ready = self.event("ready")["path"]
        assert re.fullmatch(r"/#[2-9a-hjkmnp-z]{20}", ready), ready
        # The page's address, and the key that only the code on the screen carries.
        self.path, self.key = "/", ready[2:]

    def close(self):
        self.control.close()
        try:
            self.process.wait(5)
        except subprocess.TimeoutExpired:
            self.process.kill()
            self.process.wait()
        self.process.stderr.close()
        self.listener.close()
        self.dir.cleanup()

    def tell(self, **message):
        self.control.sendall(json.dumps(message).encode() + b"\n")

    def event(self, name, timeout=8):
        """The next event of this name; others are kept in `seen`."""
        end = time.monotonic() + timeout
        while True:
            while b"\n" in self.buffer:
                line, self.buffer = self.buffer.split(b"\n", 1)
                got = json.loads(line)
                self.seen.append(got)
                if got["event"] == name:
                    return got
            if not select.select([self.control], [], [], max(0, end - time.monotonic()))[0]:
                raise AssertionError(f"no {name!r} event; got {self.seen[-5:]}")
            data = self.control.recv(65536)
            if not data:
                raise AssertionError(f"page ended before {name!r}: {self.process.stderr.read()!r}")
            self.buffer += data

    def quiet(self, name, seconds=0.4):
        """Assert that no event of this name arrives for a while."""
        before = len(self.seen)
        try:
            self.event(name, seconds)
        except AssertionError:
            pass
        assert not [e for e in self.seen[before:] if e["event"] == name], self.seen[before:]

    # --- the phone side

    def connect(self, ip, rcvbuf=None):
        s = Sock()
        if rcvbuf:
            s.setsockopt(socket.SOL_SOCKET, socket.SO_RCVBUF, rcvbuf)
        s.bind((ip, 0))
        s.settimeout(8)
        s.connect(("127.0.0.1", self.port))
        return s

    def send(self, s, path, method="GET", host=None, headers=()):
        hosts = [f"Host: {self.host if host is None else host}"] if host != "" else []
        s.sendall("\r\n".join([f"{method} {path} HTTP/1.1", *hosts, *headers, "", ""]).encode())

    def get(self, ip, path, **how):
        s = self.connect(ip)
        data = bytearray()
        try:
            self.send(s, path, **how)
            while chunk := s.recv(65536):
                data += chunk
        except (ConnectionResetError, BrokenPipeError):
            pass
        finally:
            s.close()
        self.wire.append(path.encode() + b"\n" + bytes(data))  # what someone listening would have
        return Reply(bytes(data))

    def hello(self, ip):
        """Scan the code and open the page: (phone, why it was turned away or None)."""
        phone = nz1.Phone(self.key)
        phone.ip = ip
        r = self.get(ip, phone.hello_path())
        assert r.status == 200, (r.status, r.body)
        return phone, phone.take(r.body)

    def open(self, ip):
        phone, away = self.hello(ip)
        assert away is None, away
        return phone

    def ask(self, phone, kind, ip=None, **what):
        """One sealed question: (status, opened answer)."""
        salt, path = phone.ask({"ask": kind, **what})
        r = self.get(ip or phone.ip, path)
        return r.status, (phone.answer(salt, kind, r.body) if r.body else None)

    def state(self, phone, have=""):
        status, answer = self.ask(phone, "state", have=have)
        assert status == 200, status
        return answer

    def number(self, phone):
        return self.state(phone)["number"]

    def approve(self, ip=PHONE):
        phone = self.open(ip)
        self.tell(choose=self.number(phone))
        self.event("approved")
        return phone

    def file_path(self, phone, n=0):
        return phone.ask({"ask": "file", "file": n})

    def fetch(self, phone, n=0, what="file", size=None, result="arrived"):
        """Ask for a file as the page does: (status, the file or the opened answer)."""
        salt, path = phone.ask({"ask": what, "file": n})
        r = self.get(phone.ip, path)
        if r.status != 200:
            return r.status, (phone.answer(salt, what, r.body) if r.body else None)
        if size is None:
            size = len(r.body) - 16 - 16 * max(1, -(-(len(r.body) - 16) // (65536 + 16)))
        plain = phone.open_stream(salt, what, n, size, r.body)
        assert int(r.headers["content-length"]) == len(r.body)
        if what == "file" and result:
            self.ask(phone, "result", file=n, attempt=r.body[:16].hex(), result=result)
        return 200, plain

    def begin(self, phone, n=0):
        """Start a download and stop reading after the headers and a little of the file."""
        s = self.connect(phone.ip, rcvbuf=65536)
        self.send(s, self.file_path(phone, n)[1])
        data = b""
        while b"\r\n\r\n" not in data or len(data.partition(b"\r\n\r\n")[2]) < 16:
            data += s.recv(4096)
        head, _, body = data.partition(b"\r\n\r\n")
        length = int(re.search(rb"Content-Length: (\d+)", head).group(1))
        return s, length, len(body), body[:16].hex()


def nz1_len(size):
    return 16 + size + 16 * max(1, -(-size // 65536))


def drain(s):
    """Read until the connection ends. Returns (bytes, ended by reset)."""
    n = 0
    try:
        while chunk := s.recv(1 << 20):
            n += len(chunk)
    except ConnectionResetError:
        return n, True
    return n, False


def reset(s):
    s.setsockopt(socket.SOL_SOCKET, socket.SO_LINGER, struct.pack("ii", 1, 0))
    s.close()


MARK = b"MARKER-only-in-the-file " * 1000
LAKE = {"name": "lake-holiday.jpg", "data": MARK}
THUMB = b"\xff\xd8\xffTHUMBNAIL"


class Case(unittest.TestCase):
    def page(self, files=(LAKE,), **how):
        p = Page(list(files), **how)
        self.addCleanup(p.close)
        return p


class Approval(Case):
    def test_nothing_about_the_file_before_approval(self):
        p = self.page([{**LAKE, "type": "Secret-type"}], preview=THUMB)
        phone, other = p.open(PHONE), p.open(OTHER)
        self.assertRegex(phone.sid, r"^[0-9a-f]{32}$")
        self.assertEqual(p.state(phone), {"state": "number", "number": p.number(phone)})
        for what in ("file", "preview"):
            status, answer = p.fetch(phone, what=what)
            self.assertEqual((status, answer["state"]), (410, "number"))
        # The page is the same for everyone and for every transfer.
        same = [re.sub(rb'nonce="[0-9a-f]+"', b"", p.get(ip, "/").body) for ip in (PHONE, OTHER)]
        self.assertEqual(same[0], same[1])
        self.assertEqual(p.get(PHONE, "/", method="HEAD").body, b"")
        number = str(p.number(phone)).encode()
        for raw in p.wire:
            for secret in (b"lake", b"holiday", b"Secret-type", b"MARKER", b"THUMB", p.key.encode(), b"disposition",
                           number + b" on the computer", b"" if raw.startswith(b"/\n") else b'"number"'):
                self.assertTrue(not secret or secret.lower() not in raw.lower(), secret)

    def test_the_chosen_phone_gets_the_file_and_the_other_does_not(self):
        p = self.page(preview=THUMB)
        mine, theirs = p.open(PHONE), p.open(OTHER)
        numbers = p.event("numbers")
        self.assertEqual(numbers["phones"], 1)
        self.assertEqual(p.event("numbers"), {**numbers, "phones": 2})
        a, b = p.number(mine), p.number(theirs)
        self.assertNotEqual(a, b)
        self.assertEqual(len(set(numbers["numbers"])), 3)
        self.assertEqual(numbers["numbers"], sorted(numbers["numbers"]))
        self.assertTrue({a, b} <= set(numbers["numbers"]))
        p.tell(choose=a)
        self.assertEqual(p.event("approved")["number"], a)
        self.assertEqual(p.state(theirs), {"state": "gone", "why": "not_chosen"})
        for what in ("file", "preview"):
            self.assertEqual(p.fetch(theirs, what=what), (410, {"state": "gone", "why": "not_chosen"}))
        self.assertEqual(p.hello(OTHER)[1], "not_chosen")
        self.assertEqual(p.hello(THIRD)[1], "not_chosen")
        state = p.state(mine)
        self.assertEqual(state, {"state": "files", "seconds": 600, "limit": 500 << 20, "files": [
            {"name": "lake-holiday.jpg", "kind": "JPEG image", "mime": "image/jpeg", "size": len(MARK), "done": False,
             "too_big": False, "preview": "image/jpeg", "preview_size": len(THUMB)}]})
        self.assertEqual(p.fetch(mine, what="preview", size=len(THUMB)), (200, THUMB))
        self.assertEqual(p.fetch(mine, size=len(MARK)), (200, MARK))
        self.assertEqual(p.event("end")["reason"], "sent")

    def test_a_number_no_phone_shows_stops_everything(self):
        p = self.page()
        phone = p.open(PHONE)
        numbers = p.event("numbers")["numbers"]
        mine = p.number(phone)
        p.tell(choose=next(n for n in range(10, 100) if n not in numbers))  # not on screen: ignored
        p.quiet("end", 0.3)
        p.tell(choose=next(n for n in numbers if n != mine))
        self.assertEqual(p.event("end")["reason"], "wrong_number")
        p.tell(choose=mine)
        p.quiet("approved", 0.3)
        self.assertEqual(p.state(phone), {"state": "gone", "why": "wrong_number"})
        self.assertEqual(p.fetch(phone), (410, {"state": "gone", "why": "wrong_number"}))
        self.assertEqual(p.hello(OTHER)[1], "wrong_number")

    def test_a_session_is_tied_to_one_phone(self):
        p = self.page()
        phone = p.approve()
        for kind in ("state", "file"):
            _, path = phone.ask({"ask": kind, "file": 0})
            r = p.get(OTHER, path)
            self.assertEqual(r.status, 404)
        self.assertEqual(p.fetch(phone), (200, MARK))

    def test_a_fourth_phone_is_told_it_is_busy(self):
        p = self.page()
        phones = [p.open(ip) for ip in (PHONE, OTHER, THIRD)]
        numbers = [p.number(phone) for phone in phones]
        self.assertEqual(len(set(numbers)), 3)
        self.assertEqual(p.hello(FOURTH)[1], "busy")
        # A place is one exchange of keys. The first phone's address gets no fourth one either.
        self.assertEqual(p.hello(PHONE)[1], "busy")
        self.assertEqual(p.number(phones[0]), numbers[0])
        try:
            p.event("no such event", 0.3)
        except AssertionError:
            pass
        self.assertEqual(len([e for e in p.seen if e["event"] == "numbers"]), 3)


class Sealed(Case):
    """What the encryption is there for. Each of these went through before it."""

    def test_someone_with_the_code_who_only_listens_cannot_open_anything(self):
        # M1: a photograph of the code plus a recording of the network.
        p = self.page(preview=THUMB)
        phone = p.approve()
        salt, path = p.file_path(phone)
        recorded = p.get(PHONE, path).body
        listener = nz1.Phone(p.key)  # has the key from the code, but not the phone's secret half
        hello = next(w for w in p.wire if w.startswith(b"/h/"))
        answer = hello.partition(b"\r\n\r\n")[2]
        public = nz1.open_(nz1.derive(listener.k, phone.hello_salt, "nz1 hello answer"), answer)[1:]
        self.assertEqual(len(public), 32)  # the public halves can be read with the key; that is all
        for guess in (listener.k, public, phone.public, listener.k + public, nz1.derive(listener.k, public + phone.public, "nz1 session")):
            listener.s = nz1.derive(guess, phone.public + public, "nz1 session")
            with self.assertRaises(Exception):
                listener.open_stream(salt, "file", 0, len(MARK), recorded)
        self.assertEqual(phone.open_stream(salt, "file", 0, len(MARK), recorded), MARK)

    def test_every_try_at_a_file_is_encrypted_afresh(self):
        # M2: the same key and nonce never cover two readings of a file.
        p = self.page()
        phone = p.approve()
        bodies = []
        for _ in range(2):
            salt, path = p.file_path(phone)
            bodies.append((salt, p.get(PHONE, path).body))
        (s1, b1), (s2, b2) = bodies
        self.assertNotEqual(b1[:16], b2[:16])
        self.assertNotEqual(b1[16:], b2[16:])
        self.assertFalse(any(b1[i:i + 32] == b2[i:i + 32] for i in range(16, 2000, 32)))
        self.assertEqual(phone.open_stream(s1, "file", 0, len(MARK), b1), MARK)
        with self.assertRaises(Exception):  # and one try's answer does not open as the other's
            phone.open_stream(s2, "file", 0, len(MARK), b1)

    def test_sent_is_said_only_after_the_page_says_the_file_arrived(self):
        # M3
        p = self.page()
        phone = p.approve()
        status, plain = p.fetch(phone, result=None)
        self.assertEqual(plain, MARK)
        p.quiet("sent", 0.4)
        p.quiet("end", 0.1)
        salt, path = p.file_path(phone)
        attempt = p.get(PHONE, path).body[:16].hex()
        self.assertEqual(p.ask(phone, "result", file=0, attempt="00" * 16, result="arrived"), (200, {"ok": False}))
        p.quiet("sent", 0.2)
        self.assertEqual(p.ask(phone, "result", file=0, attempt=attempt, result="arrived"), (200, {"ok": True}))
        p.event("sent")
        self.assertEqual(p.event("end")["reason"], "sent")

    def test_a_second_device_behind_the_same_address_gets_its_own_number(self):
        # N1, before the choice: two devices behind one router look like one address.
        p = self.page()
        mine, theirs = p.open(PHONE), p.open(PHONE)
        a, b = p.number(mine), p.number(theirs)
        self.assertNotEqual(a, b)
        p.tell(choose=a)  # the number the person sees on their own phone
        p.event("approved")
        self.assertEqual([e["phones"] for e in p.seen if e["event"] == "numbers"], [1, 2])
        self.assertEqual(p.state(theirs), {"state": "gone", "why": "not_chosen"})
        self.assertEqual(p.fetch(theirs), (410, {"state": "gone", "why": "not_chosen"}))
        self.assertEqual(p.ask(theirs, "result", file=0, attempt="00" * 16, result="arrived")[0], 403)
        self.assertEqual(p.fetch(mine), (200, MARK))
        self.assertEqual(p.event("end")["reason"], "sent")

    def test_after_the_choice_nobody_new_is_let_in_from_any_address(self):
        # N1, after the choice: the code was photographed and the device shares the phone's address.
        p = self.page()
        mine = p.approve()
        for ip, why in ((PHONE, "opened_again"), (OTHER, "not_chosen")):
            thief, away = p.hello(ip)
            self.assertEqual(away, why)
            self.assertIsNone(thief.s)
        p.quiet("numbers", 0.3)
        self.assertEqual([e["phones"] for e in p.seen if e["event"] == "numbers"], [1])
        self.assertEqual(p.fetch(mine), (200, MARK))
        self.assertEqual(p.event("end")["reason"], "sent")

    def test_a_number_is_given_out_once(self):
        p = self.page()
        numbers = [p.number(p.open(PHONE)) for _ in range(3)]  # the same phone, loaded three times
        self.assertEqual(len(set(numbers)), 3)
        self.assertEqual(sorted(numbers), p.event("numbers")["numbers"])
        self.assertEqual(p.hello(PHONE)[1], "busy")
        self.assertEqual(p.hello(OTHER)[1], "busy")

    def test_arrived_counts_even_if_the_connection_then_drops(self):
        # N2: the page keeps the file first and says so afterwards; the sealed word is the proof.
        p = self.page([{"name": "kite.mp4", "data": 2 << 20}])
        phone = p.approve()
        s = p.connect(PHONE)
        p.send(s, p.file_path(phone)[1])
        data = b""
        while len(data.partition(b"\r\n\r\n")[2]) < nz1_len(2 << 20):
            data += s.recv(1 << 20)
        attempt = data.partition(b"\r\n\r\n")[2][:16].hex()
        self.assertEqual(p.ask(phone, "result", file=0, attempt=attempt, result="arrived"), (200, {"ok": True}))
        p.quiet("sent", 0.2)
        reset(s)
        p.event("sent")
        self.assertEqual(p.event("end")["reason"], "sent")

    def test_only_the_chosen_phone_can_say_what_arrived(self):
        # Someone else who scanned the code has a session too, and the salt of each try is visible.
        p = self.page()
        other = p.open(OTHER)
        self.assertEqual(p.ask(other, "result", file=0, attempt="00" * 16, result="refused")[0], 403)  # before the choice
        mine = p.open(PHONE)
        p.tell(choose=p.number(mine))
        p.event("approved")
        salt, path = p.file_path(mine)
        body = p.get(PHONE, path).body
        for result in ("arrived", "refused"):
            self.assertEqual(p.ask(other, "result", file=0, attempt=body[:16].hex(), result=result), (403, None))
        p.quiet("sent", 0.3)
        p.quiet("end", 0.1)
        self.assertEqual(p.ask(mine, "result", file=0, attempt=body[:16].hex(), result="arrived"), (200, {"ok": True}))
        self.assertEqual(p.event("end")["reason"], "sent")

    def test_a_file_the_page_refused_is_never_called_sent(self):
        p = self.page()
        phone = p.approve()
        self.assertEqual(p.fetch(phone, result="refused"), (200, MARK))
        self.assertEqual(p.event("end")["reason"], "damaged")
        self.assertNotIn("sent", [e["event"] for e in p.seen])
        self.assertEqual(p.state(phone), {"state": "gone", "why": "damaged"})

    def test_a_page_that_says_nothing_is_not_finished(self):
        p = self.page(test={"retry_ms": 400})
        phone = p.approve()
        self.assertEqual(p.fetch(phone, result=None), (200, MARK))
        self.assertEqual(p.event("end")["reason"], "not_finished")
        self.assertNotIn("sent", [e["event"] for e in p.seen])

    def script(self, mode):
        """The built page script in node (scripts/send-page-order.mjs). Returns what the computer said at the end."""
        node = shutil.which("node")
        if not node:
            if os.environ.get("CI"):
                self.fail("node is needed for this test")
            self.skipTest("no node here")
        p = self.page(test={"retry_ms": 1500})
        run = subprocess.Popen([node, str(ROOT / "scripts/send-page-order.mjs"), os.environ.get("NIZHO_PAGE_JS") or str(PAGE_JS),
                                f"http://{p.host}", p.key, mode], stdout=subprocess.PIPE, text=True)
        self.addCleanup(lambda: (run.kill(), run.wait(), run.stdout.close()))
        said = []
        for line in run.stdout:
            said.append(line.split()[0])
            if said[-1] == "NUMBER":
                p.tell(choose=int(line.split()[1]))
            elif said[-1] in ("KEPT", "LOST", "TWICE"):
                break
        return said, p.event("end", 30)["reason"], [e["event"] for e in p.seen]

    def test_the_page_reports_arrived_only_after_it_kept_the_file(self):
        # N2, with the real page script and no browser: when the phone cannot keep the file, the
        # computer must not hear "arrived". The script must keep first and report after.
        said, reason, events = self.script("lose")
        self.assertEqual(said, ["NUMBER", "LOST"])
        self.assertEqual(reason, "not_finished")
        self.assertNotIn("sent", events)

    def test_the_page_reports_arrived_when_it_kept_the_file(self):
        said, reason, events = self.script("keep")
        self.assertEqual((said, reason), (["NUMBER", "KEPT"], "sent"))

    def test_the_computer_hears_arrived_before_the_browser_is_asked_to_save(self):
        # iPhone 16, 28 Dec: Safari's question about saving held the page still, so the word never came.
        said, reason, _ = self.script("still")
        self.assertEqual((said, reason), (["NUMBER", "KEPT"], "sent"))

    def test_a_silent_computer_does_not_hold_back_the_saving(self):
        said, reason, _ = self.script("hang")
        self.assertEqual((said, reason), (["NUMBER", "KEPT"], "not_finished"))

    def test_someone_who_saved_the_file_already_is_not_asked_again(self):
        said, _, _ = self.script("tap")
        self.assertEqual(said, ["NUMBER", "KEPT"])

    def test_a_running_download_is_not_covered_by_the_code_has_stopped(self):
        # The port closed while the file was on its way: the page waits for the file and offers it.
        said, reason, _ = self.script("away")
        self.assertEqual((said, reason), (["NUMBER", "KEPT"], "not_finished"))

    def test_a_recording_holds_no_name_picture_or_number(self):
        # M4
        p = self.page([{**LAKE, "type": "Secret-type"}], preview=THUMB)
        phone = p.approve()
        p.state(phone)
        p.fetch(phone, what="preview", size=len(THUMB))
        self.assertEqual(p.fetch(phone), (200, MARK))
        p.event("end")
        self.assertGreater(len(p.wire), 5)
        for raw in p.wire:
            for secret in (b"lake", b"holiday", b"Secret-type", b"MARKER", b"THUMB", b"\xff\xd8\xff", b"jpeg", b"number",
                           b"filename", p.key.encode()):
                self.assertNotIn(secret.lower(), raw.lower(), secret)

    def test_a_device_without_the_key_takes_no_place(self):
        # M5: the id is visible on the network; it is not enough.
        p = self.page()
        phone = nz1.Phone(p.key)
        stranger = nz1.Phone("2" * 20)
        stranger.k = phone.k  # knows where to ask ...
        path = f"/h/{nz1.session_id(phone.k)}/"
        for message in (nz1.b64url(os.urandom(64)), nz1.b64url(nz1.Phone("3" * 20).hello()), "", "x" * 86):
            self.assertIn(p.get(OTHER, path + message).status, (403, 404, 0))
        self.assertEqual(p.get(OTHER, "/h/0000000000000000/" + nz1.b64url(phone.hello())).status, 404)
        p.quiet("numbers", 0.3)
        # A recorded first message, sent again by someone else, is refused too.
        real = p.open(PHONE)
        self.assertEqual(p.event("numbers")["phones"], 1)
        self.assertEqual(p.get(OTHER, real.hello_path()).status, 403)
        self.assertEqual(p.get(PHONE, real.hello_path()).status, 403)
        p.quiet("numbers", 0.3)

    def test_a_sealed_question_and_its_answer_work_once(self):
        # M6
        p = self.page()
        phone = p.approve()
        salt, path = phone.ask({"ask": "state", "have": ""})
        first = p.get(PHONE, path)
        self.assertEqual(phone.answer(salt, "state", first.body)["state"], "files")
        self.assertEqual(p.get(PHONE, path).status, 403)  # the same question again
        other_salt, other = phone.ask({"ask": "state", "have": ""})
        second = p.get(PHONE, other)
        self.assertNotEqual(first.body, second.body)
        with self.assertRaises(Exception):  # an older answer does not open as the answer to a newer question
            phone.answer(other_salt, "state", first.body)
        with self.assertRaises(Exception):  # nor as another kind of answer
            phone.answer(salt, "result", first.body)
        changed = path[:-3] + ("AAA" if not path.endswith("AAA") else "BBB")
        self.assertEqual(p.get(PHONE, changed).status, 403)

    def test_odd_questions_do_not_stop_the_program(self):
        p = self.page()
        phone = p.approve()
        odd = [[], "text", 7, None, {}, {"ask": 5}, {"ask": "file"}, {"ask": "file", "file": -1}, {"ask": "file", "file": 2 ** 70},
               {"ask": "file", "file": "0"}, {"ask": "preview", "file": 1.5}, {"ask": "result"}, {"ask": "result", "attempt": 5, "result": []},
               {"ask": "state", "have": {"a": 1}}, {"ask": "nothing"}, {"ask": "state", "have": "x" * 3000}]
        for message in odd:
            salt, path = phone.ask(message)
            self.assertIn(p.get(PHONE, path).status, (200, 403, 404, 410, 0), message)  # 0: refusals are rationed
        sealed = nz1.seal(nz1.derive(phone.s, bytes(16), "nz1 ask"), b"\xff not json")
        self.assertIn(p.get(PHONE, f"/t/{phone.sid}/{nz1.b64url(bytes(16) + sealed)}").status, (403, 0))
        for path in (f"/t/{phone.sid}/", f"/t/{phone.sid}/!!", f"/t/{phone.sid}/" + "A" * 7000, "/h//", "/h/" + "0" * 16 + "/", "/t//x",
                     f"/h/{nz1.session_id(phone.k)}/" + "A" * 5, "/%00", "/t/" + "f" * 32 + "/AAAA"):
            self.assertIn(p.get(OTHER, path).status, (0, 400, 403, 404), path)
        self.assertIsNone(p.process.poll())
        self.assertEqual(p.fetch(phone), (200, MARK))
        self.assertEqual(p.event("end")["reason"], "sent")

    def test_a_file_over_the_limit_is_not_sent_any_other_way(self):
        p = self.page([{"name": "big.bin", "data": 3 << 20}], limit=2 << 20)
        phone = p.approve()
        self.assertTrue(p.state(phone)["files"][0]["too_big"])
        self.assertEqual(p.fetch(phone), (413, {"error": "too_big"}))
        for path in ("/d/0", f"/s/{phone.sid}/d/0", f"/t/{phone.sid}/d/0", f"/{p.key}"):
            self.assertIn(p.get(PHONE, path).status, (404, 0))


class Web(Case):
    def test_wrong_host_and_other_websites_are_refused(self):
        p = self.page()
        phone = p.approve()
        for how in ({"host": "evil.example"}, {"host": "127.0.0.1"}, {"host": f"localhost:{p.port}"},
                    {"host": ""}, {"headers": [f"Host: {p.host}"]},
                    {"headers": ["Origin: http://evil.example"]},
                    {"headers": ["Sec-Fetch-Site: cross-site", "Sec-Fetch-Mode: no-cors", "Sec-Fetch-Dest: image"]}):
            for path in ("/", nz1.Phone(p.key).hello_path(), p.file_path(phone)[1]):
                r = p.get(PHONE, path, **how)
                self.assertEqual(r.status, 403, (how, path))
                self.assertEqual(r.body, b"")
        p.quiet("numbers", 0.2)
        navigation = ["Sec-Fetch-Site: cross-site", "Sec-Fetch-Mode: navigate", "Sec-Fetch-Dest: document"]
        self.assertEqual(p.get(PHONE, "/", headers=navigation).status, 200)
        for method in ("POST", "PUT", "DELETE", "OPTIONS"):
            self.assertEqual(p.get(PHONE, p.file_path(phone)[1], method=method).status, 405, method)
        self.assertEqual(p.get(PHONE, "/", headers=["Content-Length: 5"]).status, 400)

    def test_headers_of_the_page(self):
        p = self.page()
        r = p.get(PHONE, "/")
        nonce = re.search(r'<style nonce="([0-9a-f]+)"', r.text).group(1)
        self.assertEqual(r.text.count(f'nonce="{nonce}"'), 3)
        self.assertEqual(r.headers["content-security-policy"],
                         f"default-src 'none'; script-src 'nonce-{nonce}'; style-src 'nonce-{nonce}'; img-src blob: data:; "
                         "connect-src 'self'; base-uri 'none'; form-action 'none'; frame-ancestors 'none'")
        self.assertEqual((r.headers["x-content-type-options"], r.headers["cache-control"],
                          r.headers["referrer-policy"]), ("nosniff", "no-store", "no-referrer"))
        self.assertNotIn("server", r.headers)
        self.assertNotIn(socket.gethostname().encode(), r.raw)
        self.assertNotRegex(r.text, r'(src|href)="(https?:)?//')
        self.assertIn("prefers-color-scheme:dark", r.text)
        self.assertIn("Turn on JavaScript in this browser to get the file.", r.text)
        other = p.get(PHONE, p.open(PHONE).ask({"ask": "state", "have": ""})[1])
        self.assertEqual(other.headers["content-security-policy"],
                         "default-src 'none'; base-uri 'none'; form-action 'none'; frame-ancestors 'none'")

    def test_hostile_names_stay_harmless(self):
        names = ["../../etc/passwd", 'a"; filename="b.exe', "line\r\nSet-Cookie: x=1", "<script>alert(1)<x>.html",
                 "photo\u202egpj.exe", "..", "\x00\x1b[2J", "x" * 400 + ".pdf"]
        p = self.page([{"name": n, "data": b"data", "type": "<b>\r\nkind", "mime": "text/html\r\nX-Bad: 1"}
                       for n in names])
        phone = p.approve()
        listed = p.state(phone)["files"]
        self.assertEqual([f["name"] for f in listed][:2], ["passwd", 'a"; filename="b.exe'])
        for f in listed:
            for bad in ("\r", "\n", "\u202e", "\x1b", "\x00", "../", "/"):
                self.assertNotIn(bad, f["name"], repr(bad))
            self.assertLessEqual(len(f["name"]), 150)
            self.assertEqual(f["mime"], "application/octet-stream")
        for i in range(len(names)):
            salt, path = p.file_path(phone, i)
            r = p.get(PHONE, path)
            self.assertEqual(r.status, 200, names[i])
            for header in ("set-cookie", "x-bad", "content-disposition"):
                self.assertNotIn(header, r.headers)
            self.assertEqual(r.headers["content-type"], "application/octet-stream")

    def test_wrong_addresses_are_answered_slowly_and_never_stop_the_send(self):
        p = self.page()
        statuses = [p.get(OTHER, f"/guess{i:03}").status for i in range(40)]
        self.assertEqual(set(statuses), {404, 0})
        self.assertLessEqual(statuses.count(404), 20)  # 10 a second, over at most two seconds
        self.assertEqual(p.fetch(p.approve()), (200, MARK))

    def test_slow_connections_do_not_block_the_phone(self):
        p = self.page()
        idle = []
        self.addCleanup(lambda: [s.close() for s in idle])
        for i in range(20):  # five addresses, four each
            idle.append(p.connect(f"127.0.0.{9 + i % 5}"))
        for i in range(20):  # and twenty from one address, with half a request
            idle.append(p.connect("127.0.0.20"))
            try:
                idle[-1].sendall(b"GET / HT")
            except (BrokenPipeError, ConnectionResetError):
                pass
        start = time.monotonic()
        self.assertEqual(p.fetch(p.approve()), (200, MARK))
        self.assertLess(time.monotonic() - start, 2)

    def test_slow_or_huge_headers_end_the_connection(self):
        p = self.page(test={"head_ms": 300})
        s = p.connect(PHONE)
        self.addCleanup(s.close)
        start = time.monotonic()
        s.sendall(b"GET / HTTP/1.1\r\n")
        self.assertEqual(drain(s)[0], 0)
        self.assertLess(time.monotonic() - start, 2)
        r = p.get(PHONE, p.path, headers=["X-Long: " + "a" * 9000])
        self.assertEqual(r.status, 0)
        self.assertEqual(p.get(PHONE, p.path, headers=["X-Long: " + "a" * 1000]).status, 200)


class Waiting(Case):
    """The page's held question: what should I show?"""

    def held(self, p, phone, have="number", ip=None):
        s = p.connect(ip or phone.ip)
        self.addCleanup(s.close)
        s.salt, path = phone.ask({"ask": "state", "have": have})
        p.send(s, path)
        return s

    def assertHeld(self, s, seconds=0.5):
        self.assertFalse(select.select([s], [], [], seconds)[0], "the request was answered or cut")

    def answer(self, s, phone):
        data = b""
        while chunk := s.recv(4096):
            data += chunk
        r = Reply(data)
        return r.status, phone.answer(s.salt, "state", r.body)

    def test_it_is_held_until_the_choice_and_outlives_the_header_limit(self):
        p = self.page(test={"head_ms": 300})
        mine, theirs = p.open(PHONE), p.open(OTHER)
        number = p.number(mine)
        a, b = self.held(p, mine), self.held(p, theirs)
        self.assertHeld(a, 1.0)
        self.assertHeld(b, 0.1)
        start = time.monotonic()
        p.tell(choose=number)
        self.assertEqual(self.answer(a, mine)[1]["state"], "files")
        self.assertEqual(self.answer(b, theirs), (200, {"state": "gone", "why": "not_chosen"}))
        self.assertLess(time.monotonic() - start, 1)
        self.assertEqual(p.state(mine, have="number")["state"], "files")  # nothing to wait for

    def test_it_ends_after_its_time_and_when_the_send_stops(self):
        p = self.page(test={"hold_ms": 700})
        phone = p.open(PHONE)
        number = p.number(phone)
        start = time.monotonic()
        self.assertEqual(self.answer(self.held(p, phone), phone), (200, {"state": "number", "number": number}))
        self.assertTrue(0.6 < time.monotonic() - start < 3)
        q = self.page()
        phone = q.open(PHONE)
        s = self.held(q, phone)
        self.assertHeld(s)
        q.tell(stop=True)
        self.assertEqual(self.answer(s, phone), (200, {"state": "gone", "why": "stopped"}))

    def test_one_per_phone_and_tied_to_it(self):
        p = self.page()
        phone = p.open(PHONE)
        self.assertEqual(p.get(OTHER, phone.ask({"ask": "state", "have": "number"})[1]).status, 404)
        first = self.held(p, phone)
        self.assertHeld(first, 0.2)
        second = self.held(p, phone)
        self.assertEqual(drain(first)[0], 0)
        self.assertHeld(second)


class Limits(Case):
    def idle(self, p, ip):
        s = p.connect(ip)
        self.addCleanup(s.close)
        time.sleep(0.02)  # so that "oldest" is certain
        return s

    def closed(self, s, seconds=0.5):
        if not select.select([s], [], [], seconds)[0]:
            return False
        try:
            return s.recv(1) == b""
        except ConnectionResetError:
            return True

    def test_a_fifth_connection_from_one_phone_pushes_out_its_oldest(self):
        p = self.page()
        four = [self.idle(p, PHONE) for _ in range(4)]
        self.assertEqual(p.get(PHONE, p.path).status, 200)
        self.assertEqual([self.closed(s) for s in four], [True, False, False, False])

    def test_a_fifth_connection_beside_four_downloads_is_refused(self):
        p = self.page([{"name": "kite.mp4", "data": BIG}])
        phone = p.approve()
        for _ in range(4):
            s, _, _, _ = p.begin(phone)
            self.addCleanup(s.close)
        self.assertEqual(p.get(PHONE, "/").status, 0)

    def test_a_ninth_connection_pushes_out_the_oldest(self):
        p = self.page()
        eight = [self.idle(p, f"127.0.0.{10 + i}") for i in range(8)]
        self.assertEqual(p.get(PHONE, p.path).status, 200)
        self.assertEqual([self.closed(s, 0.2) for s in eight], [True] + [False] * 7)

    def test_strangers_do_not_push_out_a_connection_that_showed_the_key(self):
        picture = b"\xff\xd8\xff" + os.urandom(400_000)
        p = self.page(preview=picture)
        phone = p.approve()
        salt, path = phone.ask({"ask": "preview", "file": 0})
        slow = p.connect(PHONE, rcvbuf=4096)  # the answer does not fit: it is still being written
        self.addCleanup(slow.close)
        p.send(slow, path)
        time.sleep(0.2)
        strangers = [self.idle(p, f"127.0.0.{10 + i}") for i in range(7)]
        for i in range(8):
            self.assertEqual(p.get(f"127.0.0.{30 + i}", "/").status, 200)
        data = bytearray()
        try:
            while chunk := slow.recv(65536):
                data += chunk
        except ConnectionResetError:
            pass
        body = bytes(data).partition(b"\r\n\r\n")[2]
        self.assertEqual(len(body), nz1_len(len(picture)))
        self.assertEqual(phone.open_stream(salt, "preview", 0, len(picture), body), picture)
        self.assertTrue(any(self.closed(s, 0.1) for s in strangers))

    def test_a_held_request_is_pushed_out_last(self):
        p = self.page()
        phone = p.open(PHONE)
        p.number(phone)
        held = self.idle(p, PHONE)
        p.send(held, phone.ask({"ask": "state", "have": "number"})[1])
        time.sleep(0.1)
        seven = [self.idle(p, f"127.0.0.{10 + i}") for i in range(7)]
        self.assertEqual(p.get(OTHER, "/x").status, 404)
        self.assertTrue(self.closed(seven[0]))
        self.assertFalse(self.closed(held))


class Downloads(Case):
    def arrived(self, p, phone, attempt, n=0):
        return p.ask(phone, "result", file=n, attempt=attempt, result="arrived")

    def test_a_second_download_is_refused(self):
        p = self.page()
        phone = p.approve()
        s, length, have, attempt = p.begin(phone)
        rest, was_reset = drain(s)
        self.assertEqual((have + rest, was_reset), (length, False))
        self.assertEqual(length, 16 + len(MARK) + 16)
        self.arrived(p, phone, attempt)
        p.quiet("sent", 0.3)  # not until the phone closes
        s.close()
        p.event("sent")
        self.assertEqual(p.event("end")["reason"], "sent")
        self.assertEqual(p.fetch(phone), (410, {"state": "gone", "why": "stopped"}))
        self.assertEqual(p.hello(PHONE)[1], "stopped")

    def test_head_does_not_count(self):
        p = self.page()
        phone = p.approve()
        r = p.get(PHONE, p.file_path(phone)[1], method="HEAD")
        self.assertEqual((r.status, r.body), (404, b""))
        p.quiet("sent", 0.3)
        self.assertEqual(p.fetch(phone), (200, MARK))

    def test_a_broken_download_can_be_asked_for_again(self):
        p = self.page([{"name": "kite.mp4", "data": BIG}])
        phone = p.approve()
        s, _, _, _ = p.begin(phone)
        reset(s)
        p.event("broken")
        status, plain = p.fetch(phone, size=BIG)
        self.assertEqual((status, len(plain)), (200, BIG))
        self.assertEqual(p.event("end")["reason"], "sent")

    def test_a_phone_that_does_not_ask_again(self):
        p = self.page([{"name": "kite.mp4", "data": BIG}], test={"retry_ms": 300})
        phone = p.approve()
        s, _, _, _ = p.begin(phone)
        reset(s)
        self.assertEqual(p.event("end")["reason"], "not_finished")
        self.assertEqual(p.fetch(phone)[0], 410)

    def test_everything_received_then_reset_is_sent_once_the_page_says_it_arrived(self):
        # Some browsers end a finished download with a reset. The page's sealed word may come a moment
        # after it: both orders end the same way.
        p = self.page()
        phone = p.approve()
        s, length, have, attempt = p.begin(phone)
        while have < length:
            have += len(s.recv(65536))
        reset(s)
        p.quiet("broken", 0.3)
        p.quiet("end", 0.1)
        self.assertEqual(self.arrived(p, phone, attempt), (200, {"ok": True}))
        p.event("sent")
        self.assertEqual(p.event("end")["reason"], "sent")
        self.assertNotIn("broken", [e["event"] for e in p.seen])

    def test_everything_received_then_reset_and_no_word_from_the_page_is_not_sent(self):
        p = self.page(test={"grace_ms": 300, "retry_ms": 300})
        phone = p.approve()
        s, length, have, attempt = p.begin(phone)
        while have < length:
            have += len(s.recv(65536))
        reset(s)
        self.assertEqual(p.event("broken")["sent"], len(MARK))
        self.assertEqual(self.arrived(p, phone, attempt), (200, {"ok": False}))  # too late: that try is over
        self.assertEqual(p.event("end")["reason"], "not_finished")
        self.assertNotIn("sent", [e["event"] for e in p.seen])

    def test_a_reset_after_the_last_byte_still_lets_the_phone_ask_again(self):
        p = self.page(test={"grace_ms": 200})
        phone = p.approve()
        s, length, have, attempt = p.begin(phone)
        while have < length:
            have += len(s.recv(65536))
        reset(s)
        p.event("broken")
        self.assertEqual(p.fetch(phone), (200, MARK))
        self.assertEqual(p.event("end")["reason"], "sent")

    def test_arrived_about_a_download_that_did_not_finish_is_not_believed(self):
        p = self.page([{"name": "kite.mp4", "data": BIG}], test={"retry_ms": 300})
        phone = p.approve()
        s, _, _, attempt = p.begin(phone)
        self.assertEqual(self.arrived(p, phone, attempt), (200, {"ok": True}))
        reset(s)
        self.assertLess(p.event("broken")["sent"], BIG)
        self.assertEqual(p.event("end")["reason"], "not_finished")
        self.assertNotIn("sent", [e["event"] for e in p.seen])

    def test_no_progress_ends_it(self):
        p = self.page([{"name": "kite.mp4", "data": BIG}], test={"stall_ms": 500})
        s, _, _, _ = p.begin(p.approve())
        self.addCleanup(s.close)
        self.assertEqual(p.event("end")["reason"], "not_finished")
        self.assertLess(drain(s)[0], BIG)

    def test_a_phone_that_never_closes_is_not_counted(self):
        p = self.page(test={"stall_ms": 500})
        phone = p.approve()
        s, length, have, attempt = p.begin(phone)
        self.addCleanup(s.close)
        while have < length:
            have += len(s.recv(65536))
        self.arrived(p, phone, attempt)
        self.assertEqual(p.event("end")["reason"], "not_finished")
        self.assertNotIn("sent", [e["event"] for e in p.seen])

    def test_a_file_that_cannot_be_read(self):
        # A sysfs file that says it is 4096 bytes and fails every read.
        p = self.page([{"name": "speed", "path": "/sys/class/net/lo/speed"}])
        phone = p.approve()
        r = p.get(PHONE, p.file_path(phone)[1])
        self.assertLessEqual(len(r.body), 16)
        self.assertEqual(p.event("end")["reason"], "unreadable")

    def test_a_preview_over_512_kib_is_left_out(self):
        for size, status in ((512 * 1024, 200), (512 * 1024 + 1, 404)):
            picture = b"\xff\xd8" + bytes(size - 2)
            p = self.page(preview=picture)
            phone = p.approve()
            self.assertEqual(p.state(phone)["files"][0]["preview_size"], size if status == 200 else None)
            got = p.fetch(phone, what="preview", size=size)
            self.assertEqual(got, (200, picture) if status == 200 else (404, {"error": "none"}))

    def check_changed(self, change):
        p = self.page([{"name": "kite.mp4", "data": BIG}])
        phone = p.approve()
        s, length, have, _ = p.begin(phone)
        self.addCleanup(s.close)
        time.sleep(0.2)
        change(p.paths[0])
        rest, was_reset = drain(s)
        self.assertLess(have + rest, length, "the phone was given a full-length file")
        self.assertTrue(was_reset)
        self.assertEqual(p.event("end")["reason"], "changed")
        self.assertNotIn("sent", [e["event"] for e in p.seen])
        self.assertEqual(p.fetch(phone)[0], 410)

    def test_a_file_that_shrinks_never_ends_as_complete(self):
        self.check_changed(lambda path: os.truncate(path, BIG // 2))

    def test_a_file_rewritten_at_the_same_size_never_ends_as_complete(self):
        def rewrite(path):
            with open(path, "r+b") as f:
                f.write(b"new")
        self.check_changed(rewrite)

    def test_a_file_changed_before_the_download_is_not_sent(self):
        p = self.page()
        phone = p.approve()
        with open(p.paths[0], "ab") as f:
            f.write(b"more")
        salt, path = p.file_path(phone)
        r = p.get(PHONE, path)
        self.assertEqual(r.status, 410)
        self.assertEqual(phone.answer(salt, "file", r.body), {"error": "stopped"})
        self.assertEqual(p.event("end")["reason"], "changed")

    def test_several_files_each_once(self):
        p = self.page([{"name": "lake.jpg", "data": b"one"}, {"name": "hills.jpg", "data": b""}])
        phone = p.approve()
        listed = p.state(phone)["files"]
        self.assertEqual([(f["name"], f["size"], f["done"]) for f in listed], [("lake.jpg", 3, False), ("hills.jpg", 0, False)])
        self.assertEqual(p.fetch(phone, 0), (200, b"one"))
        self.assertEqual(p.event("sent")["file"], 0)
        self.assertEqual(p.fetch(phone, 0), (410, {"error": "stopped"}))
        self.assertTrue(p.state(phone)["files"][0]["done"])
        p.quiet("end", 0.3)
        self.assertEqual(p.fetch(phone, 1), (200, b""))  # an empty file is one sealed, empty chunk
        self.assertEqual(p.event("end")["reason"], "sent")
        self.assertEqual(p.get(PHONE, phone.ask({"ask": "file", "file": 2})[1]).status, 403)


class Lifetime(Case):
    def test_stop(self):
        p = self.page()
        phone = p.approve()
        p.tell(stop=True)
        self.assertEqual(p.event("end")["reason"], "stopped")
        self.assertEqual(p.fetch(phone), (410, {"state": "gone", "why": "stopped"}))

    def test_time_runs_out_and_the_program_leaves(self):
        p = self.page(seconds=1, test={"linger_ms": 500})
        self.assertEqual(p.event("end")["reason"], "timeout")
        self.assertEqual(p.hello(PHONE)[1], "time_ran_out")
        self.assertEqual(p.process.wait(3), 0)

    def test_time_ran_out_is_not_said_after_a_file_went(self):
        p = self.page([{"name": "a", "data": b"one"}, {"name": "b", "data": b""}], seconds=2)
        phone = p.approve()
        self.assertEqual(p.fetch(phone, 0), (200, b"one"))
        p.event("sent")
        # The second, empty file must not make the program forget that the first one went.
        self.assertEqual(p.event("end")["reason"], "timeout")
        self.assertEqual(p.state(phone), {"state": "gone", "why": "stopped"})

    def test_the_program_goes_when_the_window_does(self):
        p = self.page()
        p.control.close()
        self.assertEqual(p.process.wait(3), 0)


class Confined(Case):
    def refused(self, command):
        control, theirs = socket.socketpair()
        with control, theirs:
            r = subprocess.run([*command, str(theirs.fileno())], pass_fds=[theirs.fileno()],
                               capture_output=True, text=True, timeout=10)
        self.assertEqual(r.returncode, 2, r.stderr)
        return r.stderr

    def test_the_release_program_will_not_run_in_the_open(self):
        self.assertIn("not inside bubblewrap", self.refused([str(RELEASE)]))
        self.assertIn("usage", self.refused([str(RELEASE), "--open-for-tests"]))
        self.assertIn("not inside bubblewrap", self.refused([str(DEBUG)]))

    def test_the_release_program_will_not_run_with_the_network_or_etc_in_reach(self):
        etc = bwrap(RELEASE)
        etc[etc.index("--"):etc.index("--")] = ["--ro-bind", "/etc", "/etc"]
        self.assertIn("/etc is visible", self.refused(etc))
        if {name for _, name in socket.if_nameindex()} <= {"lo"} and not os.environ.get("CI"):
            self.skipTest("needs a network interface: with only lo here, there is no network to see")
        shared = bwrap(RELEASE)
        shared.insert(shared.index("--unshare-all") + 1, "--share-net")
        self.assertIn("network is visible", self.refused(shared))

    def test_five_gib_from_the_release_program_inside_bubblewrap(self):
        size = 5 << 30
        p = self.page([{"name": "disk.img", "data": size}], command=bwrap(RELEASE), limit=size)
        phone = p.approve()
        self.assertEqual(p.state(phone)["files"][0]["size"], size)
        s = p.connect(PHONE)
        salt, path = p.file_path(phone)
        p.send(s, path)
        buffer = bytearray(1 << 20)
        head, total, first, last = b"", 0, b"", b""
        while n := s.recv_into(buffer):
            # Read its progress as the window does: after about 280 unread events it waits (70 s on a slow computer).
            if select.select([p.control], [], [], 0)[0]:
                p.buffer += p.control.recv(65536)
            if not total:
                head += bytes(buffer[:n])
                if b"\r\n\r\n" in head:
                    first = head.partition(b"\r\n\r\n")[2]
                    total = len(first)
            else:
                total += n
            last = (last + bytes(buffer[:n]))[-(4096 + 16):]
        s.close()
        chunks = size // 65536
        self.assertIn(f"Content-Length: {16 + size + 16 * chunks}\r\n".encode(), head)
        self.assertEqual(total, 16 + size + 16 * chunks)
        # The last chunk opens with the counter and the end mark where they belong (the file is all zeros).
        from cryptography.hazmat.primitives.ciphers.aead import ChaCha20Poly1305
        aead = ChaCha20Poly1305(nz1.derive(phone.s, salt + first[:16], f"nz1 file|0|{size}"))
        full = bytes(65536 - 4096) + bytes(4096)
        sealed = aead.encrypt((chunks - 1).to_bytes(11, "big") + b"\x01", full, None)
        self.assertEqual(sealed[-(4096 + 16):], last)
        p.ask(phone, "result", file=0, attempt=first[:16].hex(), result="arrived")
        self.assertEqual(p.event("end", 20)["reason"], "sent")

    def test_inside_bubblewrap_nothing_else_can_be_done(self):
        outside = socket.socket()
        outside.bind(("127.0.0.1", 0))
        outside.listen(8)
        self.addCleanup(outside.close)
        listener = socket.socket()
        listener.bind(("127.0.0.1", 0))
        listener.listen(1)
        control, theirs = socket.socketpair()
        with listener, control, theirs, tempfile.TemporaryDirectory(prefix="nizho-send-page-test-") as folder:
            path = Path(folder) / "file"
            path.write_bytes(b"x")
            path.chmod(0o600)
            readonly = os.open(path, os.O_RDONLY)
            self.addCleanup(os.close, readonly)
            control.sendall(json.dumps({"listen": listener.fileno(), "files": [
                {"fd": readonly, "name": "x", "size": 1}]}).encode() + b"\n")
            command = bwrap(DEBUG) + ["--probe", str(outside.getsockname()[1]), str(theirs.fileno())]
            r = subprocess.run(command, pass_fds=[theirs.fileno(), listener.fileno(), readonly],
                               capture_output=True, text=True, timeout=10)
            self.assertEqual(r.returncode, 0, r.stderr)
            self.assertEqual(json.loads(r.stdout), dict.fromkeys(
                ("passwd", "connect", "reuse", "reuse_shutdown", "fchmod", "fsetxattr", "ioctl", "unshare",
                 "setns", "clone"), False))
            self.assertEqual(path.stat().st_mode & 0o777, 0o600)
            self.assertEqual(os.listxattr(path), [])

    def test_a_socket_on_every_address_is_refused(self):
        # In a network of its own with nothing but loopback, so nothing is opened to the outside.
        script = """
import json, os, socket, sys
listener = socket.socket()
listener.bind(("0.0.0.0", 0))
listener.listen(1)
window, page = socket.socketpair()
data = os.open("/usr/bin/env", os.O_RDONLY)
window.sendall(json.dumps({"listen": listener.fileno(), "files": [{"fd": data, "name": "x", "size": 1}]}).encode() + b"\\n")
for fd in (listener.fileno(), page.fileno(), data):
    os.set_inheritable(fd, True)
window.set_inheritable(True)
os.execv(sys.argv[1], [sys.argv[1], "--open-for-tests", str(page.fileno())])
"""
        r = subprocess.run(["timeout", "5", "unshare", "--user", "--map-root-user", "--net",
                            sys.executable, "-I", "-c", script, str(DEBUG)], capture_output=True, timeout=10)
        self.assertEqual(r.returncode, 2, r.stderr)
        self.assertIn(b"must be bound to one IPv4 address", r.stderr)

    def test_a_file_open_for_writing_is_not_accepted(self):
        listener = socket.socket()
        listener.bind(("127.0.0.1", 0))
        listener.listen(1)
        control, theirs = socket.socketpair()
        with listener, control, theirs, tempfile.TemporaryFile() as data:
            control.sendall(json.dumps({"listen": listener.fileno(), "files": [
                {"fd": data.fileno(), "name": "x", "size": 0}]}).encode() + b"\n")
            r = subprocess.run([str(DEBUG), "--open-for-tests", str(theirs.fileno())], capture_output=True,
                               pass_fds=[theirs.fileno(), listener.fileno(), data.fileno()], timeout=10)
        self.assertEqual(r.returncode, 2)
        self.assertIn(b"not open read-only", r.stderr)


def main(patterns):
    """The cases are independent and mostly wait, so they run at the same time. -k NAME picks some."""
    loader = unittest.TestLoader()
    loader.testNamePatterns = [f"*{p}*" for p in patterns] or None

    def flat(suite):
        for item in suite:
            yield from flat(item) if isinstance(item, unittest.TestSuite) else [item]

    cases = list(flat(loader.loadTestsFromModule(sys.modules[__name__])))
    setUpModule()

    def run(case):
        result = unittest.TestResult()
        case.run(result)
        return case, result

    start, failed = time.monotonic(), 0
    with concurrent.futures.ThreadPoolExecutor(8) as pool:
        for case, result in pool.map(run, cases):
            for test, why in result.skipped:
                print(f"SKIP: {test.id()}: {why}")
            for kind, problems in (("FAIL", result.failures), ("ERROR", result.errors)):
                for test, text in problems:
                    failed += 1
                    print(f"{kind}: {test.id()}\n{text[:3000]}")
    print(f"Ran {len(cases)} tests in {time.monotonic() - start:.1f}s")
    print(f"FAILED ({failed})" if failed else "OK")
    return 1 if failed or not cases else 0


if __name__ == "__main__":
    if not shutil.which("bwrap"):
        print("SKIP: needs bwrap (bubblewrap)")
        sys.exit(1 if os.environ.get("CI") else 0)
    wanted = sys.argv[1:]
    if wanted[::2] != ["-k"] * (len(wanted) // 2) or len(wanted) % 2:
        raise SystemExit("usage: test-send-page.py [-k NAME]...")
    sys.exit(main(wanted[1::2]))
