#!/usr/bin/env python3
"""The Quick Share way of the "Send to phone" window: the real window and the real nizho-send-quick in its
real sandbox, a pretend port helper, and pretend phones on a pretend network.

    python3 -I scripts/test-send-quick-window.py [unittest names]

Nothing touches the computer's own network or session. The script starts itself again inside new user and
network namespaces, as scripts/test-send-quick.py does, and uses that script's network and the X server, bus
and folders of scripts/test-send-window.py. Needs what those two need.
"""
import base64
import importlib.util
import os
import socket
import subprocess
import sys
import time
import unittest
import warnings
from pathlib import Path

sys.dont_write_bytecode = True
HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
import quick_phone as qp  # noqa: E402


def script(name):
    spec = importlib.util.spec_from_file_location(name.replace("-", "_"), HERE / f"{name}.py")
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


net, window = script("test-send-quick"), script("test-send-window")
HOME = f"Home-5G|lap0|{net.LAPTOP}|home"
AWAY = f"Campus-WiFi|lap0|{net.LAPTOP}|away"
NAME = "Zebra phone"
FILE = b"picture " * 40_000
DISPLAY = None


def setUpModule():
    global DISPLAY
    # The phones are forked while the windows' output is read in threads; they use nothing of those.
    warnings.simplefilter("ignore", DeprecationWarning)
    warnings.simplefilter("ignore", ResourceWarning)
    net.setUpModule()
    server = window.Xvfb()
    unittest.addModuleCleanup(server.close)
    DISPLAY = server.display


class Desk(window.Desk):
    def __init__(self, net=HOME, remembered="quick-share\n", helper="ok", env=None):
        # The helper also writes down what the real one looks at: who listens on the group's port.
        super().__init__(DISPLAY, net=net, helper=helper, env={"NIZHO_SEND_QUICK": str(window.TARGET / "debug/nizho-send-quick"), **(env or {})})
        helper = self.dir / "helper"
        text = helper.read_text()
        helper.write_text(text.replace("#!/bin/sh\n", f"#!/bin/sh\nss -Hlune | awk '{{print $4}}' >> '{self.dir}/listening'\n"))
        self.choice = self.dir / "config/nizho/phone-transfer"
        if remembered is not None:
            self.choice.parent.mkdir()
            self.choice.write_text(remembered)

    def programs(self):
        ours = (str(self.dir / "helper"), "/nizho-send-page", "/nizho-send-quick", "--cap-drop ALL")
        return {pid: cmd for pid, cmd in window.descendants(self.process.pid).items() if any(o in cmd for o in ours)}

    def pick(self, title):
        self.press("Other ways")
        self.press(title)

    def errors(self):
        path = self.dir / "stderr"
        return path.read_text() if path.exists() else ""


class Window(unittest.TestCase):
    def desk(self, **how):
        desk = Desk(**how)
        self.addCleanup(desk.close)
        return desk

    def code(self, desk):
        """Starts the window and returns the bytes of the Quick Share code it shows."""
        desk.start(desk.file(data=FILE))
        return self.shown(desk)

    def shown(self, desk):
        url = desk.screen("Waiting")["url"]
        self.assertTrue(url.startswith("https://quickshare.google/qrcode#key="), url)
        return base64.urlsafe_b64decode(url.split("#key=")[1] + "=")

    def phone(self, key, script, address=net.PHONE):
        """A phone that scanned the code; `script(phone, report)` says what it does once it has asked."""
        def action(report):
            listener = socket.socket()
            listener.bind((address, 0))
            listener.listen(1)
            group = qp.group_socket("ph0", address)
            packet = net.announce(key, NAME, port=listener.getsockname()[1], address=address)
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
            script(phone, report)
            phone.rest()
            report(f"end {len(phone.got)} {bytes(phone.got) == FILE}")

        child, reports = net.in_phones_network(action)
        self.addCleanup(lambda: (net.gone(child), reports.close()))
        return reports

    def accepted(self, desk):
        """The phone accepted before a number was chosen: the same screen with other words."""
        desk.screen("Choose", phones="1")
        return desk.screen("Choose", phones="11")

    def nothing_left(self, desk):
        window.wait_for("the programs to end", lambda: not desk.programs())
        self.assertEqual(desk.closed(), len(desk.opened()))

    def says_nobody(self, desk, *digits):
        log = desk.errors()
        for word in (NAME, "Zebra", "10.77.", "lake", "quickshare", "Home-5G", *digits):
            self.assertNotIn(word, log)

    def test_picked_in_the_menu_the_whole_way_and_remembered(self):
        desk = self.desk(remembered=None)
        desk.start(desk.file(data=FILE))
        self.assertTrue(desk.screen("Waiting")["url"].startswith(f"http://{net.LAPTOP}:"), "the browser page is the way at first")
        texts = desk.texts()
        self.assertIn("Other ways", texts)
        self.assertNotIn("Quick Share", texts)
        self.assertFalse(desk.choice.exists(), "nothing is written before a choice")
        desk.pick("Quick Share")
        key = self.shown(desk)
        self.assertEqual(desk.choice.read_text(), "quick-share\n")
        self.assertEqual(desk.pages(), [], "the page is gone")
        opened = desk.opened()
        self.assertTrue(opened[1].endswith(" lap0 224.0.0.251 5353"), opened)
        self.assertEqual((desk.dir / "listening").read_text().splitlines()[-1], "224.0.0.251%lap0:5353", "what the real helper asks for")
        self.assertIn("For Android phones", desk.texts())

        def script(phone, report):
            time.sleep(1)
            self.assertEqual(len(phone.got), 0)
            phone.say(qp.RESPONSE, qp.ACCEPT)
            phone.takes_all()
            phone.leave()
        reports = self.phone(key, script)
        digits = reports.readline().strip()
        desk.screen("Found")
        numbers = desk.screen("Choose", focus="Don't send")["numbers"].split(",")
        self.assertEqual(len(set(numbers)), 3)
        self.assertIn(digits, numbers)
        self.assertEqual(desk.closed(), 2, "no phone is listened for any more")
        self.assertIn(f"{NAME} answered", desk.texts())
        desk.press(digits)
        desk.screen("TapDownload")
        desk.screen("Sending")
        desk.screen("Sent")
        self.assertIn("Every byte reached the phone, and the phone ended the transfer normally.", desk.texts())
        self.assertEqual(reports.readline().strip(), f"end {len(FILE)} True")
        self.nothing_left(desk)
        self.says_nobody(desk, digits)
        # A new file later: Quick Share again, without asking.
        desk.press("Done")
        desk.process.wait(10)
        self.shown(desk.start(desk.file()))
        # And back.
        desk.pick("Browser page")
        self.assertTrue(desk.screen("Waiting")["url"].startswith("http://"))
        self.assertEqual(desk.choice.read_text(), "browser\n")
        self.assertFalse(any("quick" in cmd for cmd in desk.programs().values()))

    def test_accept_before_the_number(self):
        desk = self.desk()
        reports = self.phone(self.code(desk), lambda phone, report: (phone.say(qp.RESPONSE, qp.ACCEPT), phone.takes_all(), phone.leave()))
        digits = reports.readline().strip()
        self.accepted(desk)
        self.assertIn("The phone accepted already.", desk.texts())
        self.assertIn("sent=0", desk.state())
        desk.press(digits)
        desk.screen("Sent", timeout=20)
        self.assertEqual(reports.readline().strip(), f"end {len(FILE)} True")

    def test_accept_before_the_number_and_nobody_saw_it(self):
        desk = self.desk()
        key = self.code(desk)
        reports = self.phone(key, lambda phone, report: phone.say(qp.RESPONSE, qp.ACCEPT))
        reports.readline()
        self.accepted(desk)
        desk.press("New code")
        self.assertNotEqual(self.shown(desk), key)
        self.assertEqual(reports.readline().strip(), "end 0 False")

    def test_the_wrong_number_sends_nothing(self):
        desk = self.desk()
        reports = self.phone(self.code(desk), lambda phone, report: phone.say(qp.RESPONSE, qp.ACCEPT))
        digits = reports.readline().strip()
        numbers = self.accepted(desk)["numbers"].split(",")
        wrong = next(n for n in numbers if n != digits)
        desk.press(wrong)
        desk.screen("WrongNumber")
        texts = desk.texts()
        self.assertIn(f"You chose {wrong} | Not the number of this connection", texts)
        self.assertIn("That wasn't the right number, so this computer stopped.", texts)
        self.assertEqual(reports.readline().strip(), "end 0 False")
        self.nothing_left(desk)
        self.says_nobody(desk, digits, wrong)

    def test_dont_send_and_the_phones_no(self):
        for press, says, kind in (("Don't send", None, None), (None, qp.REJECT, "NotTaken\\(Declined\\)"), (None, qp.NO_ROOM, "NotTaken\\(NoRoom\\)")):
            with self.subTest(kind=kind):
                desk = self.desk()
                reports = self.phone(self.code(desk), lambda phone, report: phone.say(qp.RESPONSE, says) if says else None)
                reports.readline()
                if press:
                    desk.screen("Choose")
                    desk.press(press)
                    desk.process.wait(10)
                else:
                    desk.line(f"screen {kind.replace(chr(92), '')} ")
                    self.nothing_left(desk)
                self.assertEqual(reports.readline().strip(), "end 0 False")

    def test_two_devices_stop_it(self):
        desk = self.desk()
        key = self.code(desk)
        phones = [net.announce(key, "One", port=40001), net.announce(key, "Two", port=40002, address=net.SECOND, instance=b"I0FCUUH8n14AAA")]
        child, reports = net.answering([(net.PHONE, phones[0]), (net.SECOND, phones[1])])
        self.addCleanup(lambda: (net.gone(child), reports.close()))
        desk.line("screen NotTaken(TwoPhones) ")
        self.nothing_left(desk)

    def test_nobody_answers_and_the_page_is_there(self):
        desk = self.desk(env={"NIZHO_SEND_SECONDS": "3"})
        self.code(desk)
        desk.screen("TimeOut")
        self.nothing_left(desk)
        desk.press("Use browser page")
        self.assertTrue(desk.screen("Waiting")["url"].startswith("http://"))
        self.assertEqual(desk.choice.read_text(), "quick-share\n", "only for this file")

    def test_the_port_is_refused_or_closed_early(self):
        for helper, shown in (("refuse", False), ("ends", True)):
            with self.subTest(helper=helper):
                desk = self.desk(helper=helper)
                if shown:
                    self.code(desk)
                else:
                    desk.start(desk.file())
                desk.screen("PortFailed")
                window.wait_for("the programs to end", lambda: not desk.programs())
                self.assertIn("The file was not sent" if not shown else "It was not sent", desk.texts())

    def test_the_network_changes_and_stop_and_close(self):
        desk = self.desk()
        self.code(desk)
        desk.set_net(HOME.replace("Home-5G", "Other").replace(net.LAPTOP, "10.77.0.9"))
        desk.screen("PortFailed", timeout=20)
        self.assertIn("The network connection changed, so the code stopped. The file was not sent.", desk.texts())
        self.nothing_left(desk)
        desk = self.desk()
        self.code(desk)
        desk.press("Stop")
        desk.process.wait(10)
        self.assertEqual(desk.closed(), 1)
        # The window dies: its programs do not stay.
        desk = self.desk()
        self.code(desk)
        left = set(desk.programs())
        self.assertGreaterEqual(len(left), 2)
        desk.process.kill()
        desk.process.wait()
        window.wait_for("the programs to end", lambda: not left & set(window.processes()))

    def test_only_at_home(self):
        desk = self.desk(net=AWAY)
        desk.start(desk.file())
        desk.screen("NotHome")
        desk.press("Send on Campus-WiFi")
        self.assertTrue(desk.screen("Waiting")["url"].startswith("http://"))
        desk.press("Other ways")
        time.sleep(0.5)
        self.assertIn("Only on networks marked as home", desk.texts())
        self.assertTrue(all("224.0.0.251" not in line for line in desk.opened()))
        self.assertEqual(desk.choice.read_text(), "quick-share\n", "still what was chosen")

    def test_a_damaged_choice_is_the_browser_page(self):
        for text in ("", "quick", "quick-share\nquick-share\n", "\0" * 5000):
            with self.subTest(text=text[:12]):
                desk = self.desk(remembered=text)
                desk.start(desk.file())
                self.assertTrue(desk.screen("Waiting")["url"].startswith("http://"))


def main():
    if os.environ.get("QUICK_INSIDE") == "1":
        unittest.main(verbosity=2, warnings="ignore")
        return
    bus = Path(f"/run/user/{os.getuid()}/bus")
    before = bus.stat() if bus.exists() else None
    window.build()
    env = {**os.environ, "CARGO_TARGET_DIR": str(window.TARGET), "QUICK_INSIDE": "1"}
    subprocess.run(["cargo", "build", "--locked", "-q", "-p", "nizho-send-quick"], cwd=window.WORKSPACE, env=env, check=True)
    if subprocess.run(["unshare", "-Urn", "ip", "link", "add", "probe0", "type", "veth", "peer", "name", "probe1"], capture_output=True).returncode:
        print("SKIPPED: no private network here (unshare -Urn with veth is not allowed).")
        return
    code = subprocess.run(["unshare", "-Urn", sys.executable, "-I", __file__, *sys.argv[1:]], env=env).returncode
    after = bus.stat() if bus.exists() else None
    assert (before and before.st_ino) == (after and after.st_ino), f"{bus} changed"
    sys.exit(code)


if __name__ == "__main__":
    main()
