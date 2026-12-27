#!/usr/bin/env python3
"""nizho-send-quick, the real program in its real sandbox, against pretend phones in a private network.

    python3 -I scripts/test-send-quick.py

Nothing here touches the computer's own network: the script starts itself again inside new user
and network namespaces (`unshare -Urn`), where it builds two pretend network cards with a
pretend network behind each. Where that is not allowed (some build machines), it says so and
checks only the known answers. Needs cargo, bwrap, unshare and ip, and the Python package
`cryptography` (the phone's side is scripts/quick_phone.py, which shares no code with the crate).

The search and the sending are driven over their control descriptor, as the window does it. The
last tests run examples/quick-phone-test.rs, which goes the whole way with the library calls the
window uses. Two tests wait a full minute for a phone that says nothing: about 2 minutes in all.
"""
import base64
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
import warnings
from pathlib import Path

sys.dont_write_bytecode = True
sys.path.insert(0, str(Path(__file__).resolve().parent))
import quick_phone as qp  # noqa: E402

ROOT = Path(__file__).resolve().parent.parent
WORKSPACE = ROOT / "nizho-shell"
TARGET = Path(os.environ.get("CARGO_TARGET_DIR") or WORKSPACE / "target")
PROGRAM = TARGET / "debug" / "nizho-send-quick"
TOOL = TARGET / "debug" / "examples" / "quick-phone-test"
# launch.rs, `command`: the same words in the same order (see test_the_sandbox_is_the_windows_own).
BWRAP = ["/usr/bin/bwrap", "--unshare-all", "--die-with-parent", "--new-session", "--clearenv", "--cap-drop", "ALL",
         "--ro-bind", "/usr", "/usr", "--symlink", "usr/lib", "/lib", "--symlink", "usr/lib64", "/lib64",
         "--ro-bind", str(PROGRAM), "/nizho-send-quick", "--", "/nizho-send-quick"]
LAPTOP, PHONE, SECOND, THIRD = "10.77.0.1", "10.77.0.2", "10.77.0.3", "10.77.0.4"
OTHER_CARD_PHONE = "10.78.0.2"
PHONES_NET = None  # a file descriptor of the phones' network namespace


def sh(command):
    subprocess.run(command, shell=True, check=True)


def setUpModule():
    """lap0 (10.77.0.1/24) -- ph0 (10.77.0.2, .3, .4) and lap1 (10.78.0.1/24) -- ph1 (10.78.0.2)."""
    global PHONES_NET
    ready, go = os.pipe(), os.pipe()
    holder = os.fork()
    if holder == 0:
        os.unshare(os.CLONE_NEWNET)
        os.write(ready[1], b"x")
        os.read(go[0], 1)
        sh("ip link set lo up")
        for card, addresses in (("ph0", (PHONE, SECOND, THIRD)), ("ph1", (OTHER_CARD_PHONE,))):
            for address in addresses:
                sh(f"ip addr add {address}/24 dev {card}")
            sh(f"ip link set {card} up")
        os.write(ready[1], b"x")
        while True:
            time.sleep(3600)
    os.read(ready[0], 1)
    sh("ip link set lo up")
    for laptop, phone, address in (("lap0", "ph0", LAPTOP), ("lap1", "ph1", "10.78.0.1")):
        sh(f"ip link add {laptop} type veth peer name {phone}")
        sh(f"ip link set {phone} netns {holder}")
        sh(f"ip addr add {address}/24 dev {laptop}")
        sh(f"ip link set {laptop} up")
    os.write(go[1], b"x")
    os.read(ready[0], 1)
    PHONES_NET = os.open(f"/proc/{holder}/ns/net", os.O_RDONLY)
    unittest.addModuleCleanup(os.kill, holder, 9)
    time.sleep(0.5)  # the cards need a moment before they carry group packets


def in_phones_network(action):
    """Runs `action(report)` in a child process inside the phones' network. Returns the child's
    process id and the reading end of what it reports, one line per report."""
    read_end, write_end = os.pipe()
    child = os.fork()
    if child == 0:
        os.close(read_end)
        os.setns(PHONES_NET, os.CLONE_NEWNET)
        warnings.simplefilter("ignore", ResourceWarning)  # the kernel closes the phones' sockets
        try:
            action(lambda text: os.write(write_end, (text + "\n").encode()))
        finally:
            os._exit(0)
    os.close(write_end)
    return child, os.fdopen(read_end)


def new_code():
    """The public bytes of a code, made here: the window gives them to the search."""
    private = qp.ec.generate_private_key(qp.ec.SECP256R1())
    n = private.public_key().public_numbers()
    return b"\0\0" + bytes([2 + n.y % 2]) + n.x.to_bytes(32, "big")


class Program:
    """One run of the program in bubblewrap, and the window's end of its control descriptor."""

    def __init__(self, run, first, fds, before=()):
        self.ours, theirs = socket.socketpair()
        self.process = subprocess.Popen([*BWRAP, *before, run, str(theirs.fileno())], pass_fds=[theirs.fileno(), *fds],
                                        stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL, stderr=subprocess.PIPE, text=True)
        theirs.close()
        self.lines = self.ours.makefile("r")
        self.tell(first)

    def tell(self, line):
        self.ours.sendall((line if isinstance(line, str) else json.dumps(line)).encode() + b"\n")

    def hear(self, timeout=90):
        """The next report, or None when the program is gone."""
        self.ours.settimeout(timeout)
        try:
            line = self.lines.readline()
        except ConnectionResetError:  # it ended without reading all we said
            line = ""
        return json.loads(line) if line else None

    def until(self, *events, timeout=90):
        while True:
            report = self.hear(timeout)
            assert report is not None, "the program is gone"
            if report["event"] in events:
                return report

    def end(self):
        self.lines.close()
        self.ours.close()
        try:
            self.process.wait(timeout=10)
        finally:
            self.process.kill()
            self.process.wait()
            self.process.stderr.close()

    def pid(self):
        """The program itself: bubblewrap's only grandchild."""
        for _ in range(100):
            found = subprocess.run(["pgrep", "-g", str(os.getpgid(self.process.pid)), "-x", "nizho-send-quic"], capture_output=True, text=True).stdout.split()
            for pid in found or subprocess.run(["pgrep", "-n", "-x", "nizho-send-quic"], capture_output=True, text=True).stdout.split():
                return int(pid)
            time.sleep(0.02)


def card(name):
    return socket.if_nametoindex(name)


def find(key, name="lap0", seconds=4, before=()):
    """The search as the window starts it: one socket that hears the group, one that asks it."""
    address = {"lap0": LAPTOP, "lap1": "10.78.0.1"}[name]
    hear = qp.group_socket(name)
    ask = qp.group_socket(name, address)
    ask.connect((qp.GROUP, qp.PORT))
    first = {"hear": hear.fileno(), "ask": ask.fileno(), "card": card(name), "address": address, "prefix": 24,
             "key": base64.urlsafe_b64encode(key).decode().rstrip("="), "seconds": seconds}
    program = Program("find", first, [hear.fileno(), ask.fileno()], before)
    hear.close()
    ask.close()
    return program


def answering(packets, name="ph0", wait_for_question=True, unicast=False):
    """A phone process: waits for the laptop's question, reports it, then sends `packets`, a
    list of (source address, bytes), to the group every 0.3 s."""
    def action(report):
        listener = qp.group_socket(name)
        if wait_for_question:
            data, sender = listener.recvfrom(9000)
            report(f"question {sender[0]} {sender[1]} {data.hex()}")
        senders = {source: qp.group_socket(name, source) for source in {source for source, _ in packets}}
        for _ in range(20):
            for source, packet in packets:
                senders[source].sendto(packet, (LAPTOP if unicast else qp.GROUP, qp.PORT))
            time.sleep(0.3)
    return in_phones_network(action)


def gone(child):
    try:
        os.kill(child, 9)
    except ProcessLookupError:
        pass
    os.waitpid(child, 0)


def announce(key, name="phone", port=40123, address=PHONE, instance=b"I0FBQUH8n14AAA", **how):
    return qp.announcement(instance, b"Android-1", port, address, qp.endpoint_info(key, name, **how))


class Find(unittest.TestCase):
    def result(self, key, packets, **how):
        phone, reports = answering(packets, **how)
        program = find(key)
        try:
            self.assertEqual(program.hear(), {"event": "looking"})
            answer = program.hear()
            # It ends by itself, without an error.
            self.assertIsNone(program.hear())
            self.assertEqual(program.process.wait(10), 0)
            return answer
        finally:
            program.end()
            gone(phone)
            reports.close()

    def test_the_phone_that_scanned_is_found_and_only_the_group_is_asked(self):
        key = new_code()
        phone, reports = answering([(PHONE, announce(key, "Asha's phone"))])
        program = find(key)
        self.assertEqual(program.hear(), {"event": "looking"})
        # The question: from the card's address, from port 5353, one PTR question for the service.
        _, address, port, question = reports.readline().split()
        self.assertEqual((address, port), (LAPTOP, "5353"))
        expected = bytes(12)[:4] + b"\0\1" + bytes(6) + qp.dns_name([label.lower() for label in qp.SERVICE]) + b"\0\x0c\0\1"
        self.assertEqual(bytes.fromhex(question), expected)
        # While it looks: no TCP port listens anywhere. Of its two UDP sockets one is on the group
        # address, on the card: nothing sent to the laptop's own address can reach it. The other
        # is connected to the group.
        self.assertEqual(subprocess.run(["ss", "-Hltn"], capture_output=True, text=True).stdout.strip(), "")
        udp = [line.split() for line in subprocess.run(["ss", "-Huan"], capture_output=True, text=True).stdout.split("\n") if line.strip()]
        self.assertEqual(sorted((line[3], line[4]) for line in udp), sorted([("224.0.0.251%lap0:5353", "0.0.0.0:*"), (f"{LAPTOP}%lap0:5353", "224.0.0.251:5353")]))
        self.assertEqual(program.hear(), {"event": "found", "address": PHONE, "port": 40123, "name": "Asha's phone"})
        program.end()
        gone(phone)
        reports.close()

    def test_a_hidden_phone_is_found_by_its_sealed_name(self):
        key = new_code()
        self.assertEqual(self.result(key, [(PHONE, announce(key, "நிழல் phone", hidden=True))]), {"event": "found", "address": PHONE, "port": 40123, "name": "நிழல் phone"})

    def test_another_code_is_not_ours(self):
        for hidden in (False, True):
            self.assertEqual(self.result(new_code(), [(PHONE, announce(new_code(), hidden=hidden))]), {"event": "end", "reason": "nobody"})

    def test_two_devices_answering_stop_it(self):
        key = new_code()
        self.assertEqual(self.result(key, [(PHONE, announce(key)), (SECOND, announce(key, port=40999, address=SECOND, instance=b"I0JCQkL8n14AAA"))]), {"event": "end", "reason": "two"})

    def test_the_same_phone_under_a_new_name_is_one_phone(self):
        key = new_code()
        found = self.result(key, [(PHONE, announce(key)), (PHONE, announce(key, port=40999, instance=b"I0JCQkL8n14AAA"))])
        self.assertEqual((found["event"], found["address"], found["port"]), ("found", PHONE, 40999))

    def test_an_answer_that_names_another_address_does_not_count(self):
        key = new_code()
        nobody = {"event": "end", "reason": "nobody"}
        self.assertEqual(self.result(key, [(SECOND, announce(key))]), nobody)
        self.assertEqual(self.result(key, [(PHONE, announce(key, address=LAPTOP))]), nobody)
        self.assertEqual(self.result(key, [(PHONE, announce(key, port=443))]), nobody)

    def test_a_phone_behind_the_other_card_is_not_heard(self):
        key = new_code()
        self.assertEqual(self.result(key, [(OTHER_CARD_PHONE, announce(key, address=OTHER_CARD_PHONE))], name="ph1", wait_for_question=False), {"event": "end", "reason": "nobody"})

    def test_an_answer_sent_to_the_laptop_alone_is_not_heard(self):
        key = new_code()
        self.assertEqual(self.result(key, [(PHONE, announce(key))], unicast=True), {"event": "end", "reason": "nobody"})

    def test_junk_and_oversized_packets_do_not_stop_the_search(self):
        key = new_code()
        good = announce(key)
        junk = [os.urandom(n) for n in (1, 11, 12, 300, 1400)] + [good[:cut] for cut in range(0, len(good), 7)]
        junk += [good + bytes(9000 - len(good) + 1), b"\0\0\x84\0\0\0\xff\xff\0\0\0\0", good[:12] + b"\xc0\x0c" * 100]
        looped = good[:12] + b"\xc0\x0c" + good[12 + len(qp.dns_name(qp.SERVICE)):]
        packets = [(THIRD, packet) for packet in junk + [looped]] + [(PHONE, good)]
        self.assertEqual(self.result(key, packets)["event"], "found")

    def test_it_stops_when_told_and_when_the_window_is_gone(self):
        program = find(new_code(), seconds=600)
        self.assertEqual(program.hear(), {"event": "looking"})
        start = time.monotonic()
        program.tell({"stop": True})
        self.assertEqual(program.hear(), {"event": "end", "reason": "stopped"})
        program.end()
        program = find(new_code(), seconds=600)
        program.hear()
        program.end()
        self.assertEqual(program.process.returncode, 0)
        self.assertLess(time.monotonic() - start, 5)


class Sandbox(unittest.TestCase):
    def test_the_sandbox_is_the_windows_own(self):
        source = (WORKSPACE / "nizho-send-quick/src/launch.rs").read_text()
        block = source[source.index("let mut command: Vec<OsString> = ["):source.index(".map(OsString::from)")]
        self.assertEqual(re.findall(r'"([^"]+)"', block), BWRAP[:BWRAP.index("--ro-bind", 12)])

    def test_nothing_can_be_opened_or_reached_in_either_run(self):
        for run in ("find", "send"):
            program = Program(run, {}, [], before=["--probe"]) if run == "send" else find(new_code(), before=["--probe"])
            program.ours.settimeout(20)
            self.assertEqual(program.lines.readline(), "[]\n", run)
            program.end()

    def test_each_run_has_only_its_own_descriptors(self):
        program = find(new_code(), seconds=30)
        program.hear()
        self.assertEqual(self.kinds(program.pid()), ["socket"] * 3)
        program.end()
        phone = Phone(self, lambda phone, report: (phone.asks(), report(phone.digits), phone.rest()))
        phone.program.until("numbers")
        self.assertEqual(self.kinds(phone.program.pid()), ["file", "socket", "socket"])
        self.assertEqual(subprocess.run(["ss", "-Hltn"], capture_output=True, text=True).stdout.strip(), "", "no port listens on the laptop")

    def kinds(self, pid):
        found = []
        for fd in os.listdir(f"/proc/{pid}/fd"):
            if int(fd) > 2:
                found.append("socket" if os.readlink(f"/proc/{pid}/fd/{fd}").startswith("socket:") else "file")
        return sorted(found)

    def test_it_refuses_to_run_without_bubblewrap_or_with_a_bad_start(self):
        plain = subprocess.run([PROGRAM, "find", "3"], capture_output=True, text=True)
        self.assertEqual(plain.returncode, 2)
        self.assertIn("not inside bubblewrap", plain.stderr)
        self.assertEqual(subprocess.run([PROGRAM], capture_output=True).returncode, 2)
        for run, first in (("find", "nonsense"), ("find", "{}"), ("send", '{"link":1,"file":2,"name":"a","mime":"b","size":1}'), ("send", "x" * 20000)):
            program = Program(run, first, [])
            self.assertIsNone(program.hear())
            self.assertEqual(program.process.wait(10), 2)
            program.end()


class Phone:
    """A connection to a phone process that runs `action(receiver, report)`, and the program that
    sends `contents` over it."""

    def __init__(self, test, action, contents=b"FILE BYTES!", name="lake.jpg", mime="image/jpeg", address=PHONE, laptop=LAPTOP, size=None):
        def phone(report):
            listener = socket.socket()
            listener.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1)
            listener.bind((address, 0))
            listener.listen(1)
            report(str(listener.getsockname()[1]))
            receiver = qp.Receiver(listener.accept()[0])
            action(receiver, report)
        self.child, self.reports = in_phones_network(phone)
        link = socket.create_connection((address, int(self.reports.readline())), source_address=(laptop, 0))
        file = tempfile.TemporaryFile()
        file.write(contents) if size is None else file.truncate(size)
        file.flush()
        size = len(contents) if size is None else size
        self.program = Program("send", {"link": link.fileno(), "file": file.fileno(), "name": name, "mime": mime, "size": size}, [link.fileno(), file.fileno()])
        link.close()
        file.close()
        test.addCleanup(self.close)

    def close(self):
        self.program.end()
        gone(self.child)
        self.reports.close()

    def reported(self):
        return self.reports.readline().rstrip("\n")


def summary(phone, report):
    """What the phone has in the end, whatever happened."""
    phone.rest()
    report(f"{len(phone.got)} {qp.hashlib.sha256(phone.got).hexdigest()} whole={phone.whole} cancelled={qp.CANCEL in phone.heard} goodbye={phone.left}")


NOTHING = f"0 {qp.hashlib.sha256(b'').hexdigest()} whole=False cancelled=True goodbye=True"


class Send(unittest.TestCase):
    def takes_it(self, how="leave", first="number"):
        def action(phone, report):
            phone.asks()
            report(phone.digits)
            report(json.dumps(phone.told))
            if first == "phone":
                phone.say(qp.RESPONSE, qp.ACCEPT)
            else:
                time.sleep(0.5)
                phone.say(qp.RESPONSE, qp.ACCEPT)
            phone.takes_all()
            if how == "leave":
                phone.leave()
            elif how == "acknowledge":
                phone.acknowledge(phone.told["payload"])
            elif how == "close":
                phone.connection.shutdown(socket.SHUT_RDWR)
            summary(phone, report)
        return action

    def chooses(self, phone):
        numbers = phone.program.until("numbers")["numbers"]
        digits = phone.reported()
        self.assertIn(digits, numbers)
        self.assertEqual(len(set(numbers)), 3)
        return digits, [n for n in numbers if n != digits]

    def test_files_of_all_kinds_arrive_unchanged(self):
        photo = os.urandom(3_000_001)
        for contents, name, mime, kind in (
            (photo, "lake.jpg", "image/jpeg", 1),
            (b"", "empty.txt", "text/plain", 0),
            (b"x", "நிழல் படம்.txt", "text/plain", 0),
            (os.urandom(512 * 1024), "a: b?*\"<>| 100% 'ok' \\ #1.bin", "application/octet-stream", 0),
        ):
            with self.subTest(name=name):
                phone = Phone(self, self.takes_it(), contents, name, mime)
                digits, _ = self.chooses(phone)
                told = json.loads(phone.reported())
                self.assertEqual((told["name"], told["size"], told["mime"], told["kind"]), (name, len(contents), mime, kind))
                phone.program.tell({"choose": digits})
                self.assertEqual(phone.program.hear(), {"event": "chosen"})
                self.assertEqual(phone.program.until("end"), {"event": "end", "reason": "sent", "proof": "left"})
                self.assertEqual(phone.reported(), f"{len(contents)} {qp.hashlib.sha256(contents).hexdigest()} whole=True cancelled=False goodbye=True")
                self.assertIsNone(phone.program.hear())
                self.assertEqual(phone.program.process.wait(10), 0)

    def test_a_large_file_goes_without_growing_in_memory(self):
        size = 200 * 1024 * 1024
        phone = Phone(self, self.takes_it("acknowledge"), size=size, name="large.bin", mime="application/octet-stream")
        digits, _ = self.chooses(phone)
        phone.program.tell({"choose": digits})
        sent, most = 0, 0
        pid = phone.program.pid()
        while (report := phone.program.hear())["event"] != "end":
            if report["event"] == "sending":
                self.assertGreaterEqual(report["sent"], sent)
                sent = report["sent"]
                most = max(most, int(re.search(r"VmHWM:\s+(\d+)", Path(f"/proc/{pid}/status").read_text())[1]))
        self.assertEqual(report, {"event": "end", "reason": "sent", "proof": "acknowledged"})
        self.assertEqual(sent, size)
        self.assertLess(most, 32 * 1024, "KiB of memory at most")
        phone.reported()
        self.assertTrue(phone.reported().startswith(f"{size} "))

    def test_a_phone_that_accepts_first_gets_nothing_until_the_number_and_a_new_code_is_a_way_out(self):
        phone = Phone(self, self.takes_it(first="phone"))
        digits, _ = self.chooses(phone)
        self.assertEqual(phone.program.hear(), {"event": "accepted_first"})
        time.sleep(1)
        phone.program.tell({"choose": digits})
        self.assertEqual(phone.program.until("end")["reason"], "sent")

        def action(phone, report):
            phone.asks()
            report(phone.digits)
            phone.say(qp.RESPONSE, qp.ACCEPT)
            summary(phone, report)
        phone = Phone(self, action)
        self.chooses(phone)
        self.assertEqual(phone.program.hear(), {"event": "accepted_first"})
        phone.program.tell({"new_code": True})
        self.assertEqual(phone.program.hear(), {"event": "end", "reason": "new_code"})
        self.assertEqual(phone.reported(), NOTHING)

    def test_nobody_gets_contents_without_the_right_number(self):
        def eager(phone, report):
            # Accepts at once, and says it again in every way there is.
            phone.asks()
            report(phone.digits)
            phone.say(qp.RESPONSE, qp.ACCEPT)
            phone.acknowledge(phone.told["payload"])
            phone.keep_alive(False)
            summary(phone, report)

        def patient(phone, report):
            phone.asks()
            report(phone.digits)
            summary(phone, report)
        for action in (eager, patient):
            for what in ("wrong", "stop", "gone", "nonsense then wrong"):
                with self.subTest(phone=action.__name__, person=what):
                    phone = Phone(self, action)
                    digits, others = self.chooses(phone)
                    if what == "stop":
                        phone.program.tell({"stop": True})
                    elif what == "gone":
                        phone.program.ours.shutdown(socket.SHUT_RDWR)
                    else:
                        if what.startswith("nonsense"):
                            for line in ("nonsense", "{}", '{"choose":%d}' % int(digits), '{"choose":""}', '{"accepted":true}', '{"phone_answered":true}'):
                                phone.program.tell(line)
                        phone.program.tell({"choose": others[0]})
                        # Too late: the right one no longer helps.
                        phone.program.tell({"choose": digits})
                    if what != "gone":
                        self.assertEqual(phone.program.until("end")["reason"], "stopped" if what == "stop" else "wrong_number")
                    self.assertEqual(phone.reported(), NOTHING)

    def test_the_phones_no_is_told_apart(self):
        for status, reason in ((qp.REJECT, "declined"), (qp.NO_ROOM, "no_room"), (qp.UNSUPPORTED, "unsupported"), (qp.TIMED_OUT, "time_ran_out")):
            def action(phone, report, status=status):
                phone.asks()
                report(phone.digits)
                phone.say(qp.RESPONSE, status)
                summary(phone, report)
            phone = Phone(self, action)
            self.assertEqual(phone.program.until("end")["reason"], reason)
            phone.reported()
            self.assertTrue(phone.reported().startswith("0 "))

    def test_without_the_phones_word_it_is_not_sent(self):
        # At the same time, as each takes a minute: one phone has the whole file and says nothing,
        # one is suddenly out of reach in the middle of it. And one just closes.
        silent = Phone(self, self.takes_it("nothing"))
        digits, _ = self.chooses(silent)
        silent.program.tell({"choose": digits})
        silent.program.until("confirming")
        start = time.monotonic()

        def slow(phone, report):
            phone.asks()
            report(phone.digits)
            phone.say(qp.RESPONSE, qp.ACCEPT)
            while phone.take():
                time.sleep(0.05)
        vanishing = Phone(self, slow, size=100 << 20, address=OTHER_CARD_PHONE, laptop="10.78.0.1")
        digits, _ = self.chooses(vanishing)
        vanishing.program.tell({"choose": digits})
        while vanishing.program.until("sending")["sent"] == 0:
            pass
        sh("ip link set lap1 down")
        self.addCleanup(sh, "ip addr replace 10.78.0.1/24 dev lap1")
        self.addCleanup(sh, "ip link set lap1 up")

        closing = Phone(self, self.takes_it("close"))
        digits, _ = self.chooses(closing)
        closing.program.tell({"choose": digits})
        self.assertEqual(closing.program.until("end"), {"event": "end", "reason": "unconfirmed"})

        self.assertEqual(silent.program.until("end"), {"event": "end", "reason": "unconfirmed"})
        self.assertGreater(time.monotonic() - start, 55)
        self.assertEqual(vanishing.program.until("end"), {"event": "end", "reason": "lost"})
        self.assertLess(time.monotonic() - start, 75)

    def test_signs_of_life_go_both_ways_while_the_phone_asks(self):
        def action(phone, report):
            phone.asks()
            report(phone.digits)
            phone.keep_alive(False)
            start = time.monotonic()
            signs = []
            while len(signs) < 3:
                frame = phone.receive()
                if frame[1] == [5]:
                    signs.append((qp.fields(frame[6][0])[1][0], round((time.monotonic() - start) / 10)))
            report(str(signs))
            summary(phone, report)
        phone = Phone(self, action)
        phone.program.until("numbers")
        phone.reported()
        self.assertEqual(phone.reported(), "[(1, 0), (0, 1), (0, 2)]")

    def test_hostile_phones_get_nothing_and_do_no_harm(self):
        size = struct.Struct(">I").pack

        def sealed(message):
            return lambda phone: phone.send(message)
        acts = {
            "accepts what was not asked": lambda phone: phone.say(qp.RESPONSE, qp.ACCEPT),
            "sends a file": sealed(qp.number(1, 1) + qp.blob(2, qp.number(1, 3) + qp.blob(4, qp.number(1, 1) + qp.blob(2, qp.number(1, 7) + qp.number(2, 2) + qp.number(3, 5)) + qp.blob(3, qp.number(1, 1) + qp.blob(3, b"hello"))))),
            "a huge message": sealed(qp.number(1, 1) + qp.blob(2, qp.number(1, 3) + qp.blob(4, qp.number(1, 1) + qp.blob(2, qp.number(1, 7) + qp.number(2, 1) + qp.number(3, 1 << 40)) + qp.blob(3, qp.blob(3, b"x"))))),
            "a negative size": sealed(qp.number(1, 1) + qp.blob(2, qp.number(1, 3) + qp.blob(4, qp.number(1, 1) + qp.blob(2, qp.number(1, 7) + qp.number(2, 1) + qp.number(3, -1)) + qp.blob(3, qp.blob(3, b"x"))))),
            "a frame of 4 GiB": lambda phone: phone.connection.sendall(size(0xFFFFFFFF) + b"x"),
            "random bytes": lambda phone: phone.connection.sendall(size(200) + os.urandom(200)),
            "an unsealed frame": lambda phone: phone.write_plain(qp.number(1, 1) + qp.blob(2, qp.number(1, 5))),
            "a flood": lambda phone: [phone.keep_alive(True) for _ in range(500)],
        }
        for what, act in acts.items():
            with self.subTest(what=what):
                def action(phone, report, act=act):
                    try:
                        act(phone)
                    except (BrokenPipeError, ConnectionResetError):
                        pass
                    phone.rest()
                    report(f"{len(phone.got)} {phone.told}")
                phone = Phone(self, action)
                start = time.monotonic()
                self.assertEqual(phone.program.until("end"), {"event": "end", "reason": "failed"})
                self.assertLess(time.monotonic() - start, 6)
                self.assertEqual(phone.reported(), "0 None")


class WholeWay(unittest.TestCase):
    """examples/quick-phone-test.rs: the code on the screen, the search, the connection, the file."""

    def setUp(self):
        self.home = Path(tempfile.mkdtemp())
        self.addCleanup(shutil.rmtree, self.home)
        shutil.copy(TOOL, self.home)
        shutil.copy(PROGRAM, self.home)
        (self.home / "files").mkdir()
        (self.home / "files" / "நிழல் #1.jpg").write_bytes(b"picture " * 1000)
        (self.home / "secret.txt").write_text("not for sending")

    def tool(self, *args):
        return subprocess.Popen([self.home / TOOL.name, *args], stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True)

    def test_only_files_of_the_test_folder_can_be_sent(self):
        files = self.home / "files"
        (files / "link.txt").symlink_to(self.home / "secret.txt")
        (files / "folder").mkdir()
        (files / "folder" / "a.txt").write_text("a")
        os.mkfifo(files / "pipe")
        for name in ("../secret.txt", str(self.home / "secret.txt"), "/etc/passwd", "link.txt", "folder", "folder/a.txt", "..", ".", "", "pipe", "missing.txt", "files/../../secret.txt"):
            with self.subTest(name=name):
                tool = self.tool("lap0", name)
                out, _ = tool.communicate(timeout=10)
                self.assertEqual(tool.returncode, 2)
                self.assertIn("own folder", out)
                self.assertNotIn("quickshare.google", out)

    def phone(self, link, accept_first):
        """A phone that scanned `link`: announces itself, then takes the file."""
        key = base64.urlsafe_b64decode(link.split("#key=")[1] + "=")

        def action(report):
            listener = socket.socket()
            listener.bind((PHONE, 0))
            listener.listen(1)
            group = qp.group_socket("ph0", PHONE)
            packet = announce(key, "Asha's phone", port=listener.getsockname()[1], hidden=True)
            listener.settimeout(0.3)
            while True:
                group.sendto(packet, (qp.GROUP, qp.PORT))
                try:
                    connection = listener.accept()[0]
                    break
                except TimeoutError:
                    pass
            connection.settimeout(None)
            phone = qp.Receiver(connection)
            phone.asks()
            report(phone.digits)
            if accept_first:
                phone.say(qp.RESPONSE, qp.ACCEPT)
            else:
                time.sleep(1)
                phone.say(qp.RESPONSE, qp.ACCEPT)
                phone.takes_all()
                phone.leave()
            summary(phone, report)
        return in_phones_network(action)

    def line_with(self, tool, text):
        for line in tool.stdout:
            if text in line:
                return line.strip()
        self.fail(f"the tool ended without: {text}")

    def test_from_the_code_to_the_phones_word_with_a_new_code_in_between(self):
        name = "நிழல் #1.jpg"
        tool = self.tool("lap0", name)
        self.addCleanup(lambda: (tool.kill(), tool.wait(), tool.stdin.close(), tool.stdout.close()))
        # First a phone that accepts before the number was chosen: "n" makes a new code.
        first_link = self.line_with(tool, "https://quickshare.google/")
        phone, reports = self.phone(first_link, True)
        self.line_with(tool, "accepted already")
        tool.stdin.write("n\n")
        tool.stdin.flush()
        reports.readline()
        self.assertEqual(reports.readline().strip(), NOTHING)
        gone(phone)
        reports.close()
        # Then the usual order, under another code.
        link = self.line_with(tool, "https://quickshare.google/")
        self.assertNotEqual(link, first_link)
        phone, reports = self.phone(link, False)
        self.line_with(tool, "Which number does it show?")
        tool.stdin.write(reports.readline())
        tool.stdin.flush()
        self.line_with(tool, "Right number")
        self.assertIn("SENT. The phone has every byte", self.line_with(tool, "==>"))
        contents = (self.home / "files" / name).read_bytes()
        self.assertEqual(reports.readline().strip(), f"{len(contents)} {qp.hashlib.sha256(contents).hexdigest()} whole=True cancelled=False goodbye=True")
        gone(phone)
        reports.close()
        self.assertEqual(tool.wait(10), 0)
        # The log: two lines that name nobody.
        log = (self.home / "results.txt").read_text().splitlines()
        self.assertEqual(len(log), 2)
        self.assertIn("sent, phone left", log[1])
        for word in ("Asha", "10.77", "நிழல்", "quickshare"):
            self.assertNotIn(word, "\n".join(log))


def main():
    if os.environ.get("QUICK_INSIDE") == "1":
        unittest.main(verbosity=2)
        return
    subprocess.run([sys.executable, "-I", str(Path(__file__).with_name("quick-vectors.py"))], check=True)
    env = {**os.environ, "CARGO_TARGET_DIR": str(TARGET)}
    subprocess.run(["cargo", "build", "--locked", "-p", "nizho-send-quick", "--bins", "--examples"], cwd=WORKSPACE, env=env, check=True)
    can = shutil.which("unshare") and shutil.which("ip") and subprocess.run(
        ["unshare", "-Urn", "ip", "link", "add", "probe0", "type", "veth", "peer", "name", "probe1"], capture_output=True).returncode == 0
    if not can:
        print("SKIPPED: no private network here (unshare -Urn with veth is not allowed). Only the known answers were checked.")
        return
    sys.exit(subprocess.run(["unshare", "-Urn", sys.executable, "-I", __file__, *sys.argv[1:]], env={**env, "QUICK_INSIDE": "1"}).returncode)


if __name__ == "__main__":
    main()
