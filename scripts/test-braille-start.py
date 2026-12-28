#!/usr/bin/env python3
"""Pretend USB devices against 72-nizho-braille.rules: brltty starts for braille displays, never for a board.

Also with stand-ins for logind and brltty: brltty runs only while someone uses the desktop and it is not locked.
Needs no root and no device. Run: python3 -I scripts/test-braille-start.py
"""

import json
import os
import re
import shutil
import subprocess
import sys
import tempfile
import time
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
RULES = ROOT / "system/udev/72-nizho-braille.rules"
UNIT = ROOT / "system/systemd/nizho-braille@.service"
SESSION = ROOT / "system/nizho-braille-session"

# One display of each maker.
DISPLAYS = {"0798:0640": "Alva BC640", "0904:2002": "Baum EcoVario 40", "0f4e:0114": "Freedom Scientific Focus",
            "1c71:c131": "HumanWare Brailliant BI 40X", "1fe4:0054": "Handy Tech Active Braille"}
OTHERS = {"1a86:7523": "CH340 board", "1a86:55d3": "CH343 board", "1a86:55d4": "CH9102 board", "10c4:ea60": "CP210x board",
          "0403:6001": "FTDI FT232", "0403:6010": "FTDI FT2232", "0403:6015": "FTDI FT231X", "067b:2303": "PL2303 cable",
          "2341:0043": "Arduino Uno", "2e8a:0005": "Raspberry Pi Pico", "303a:1001": "ESP32-S3", "0483:5740": "STM32 board",
          "0483:374b": "ST-LINK", "c251:2710": "Keil ULink", "0403:fe72": "a display with FTDI's maker number",
          "0483:a1d3": "a display with ST's maker number", "045e:930a": "a display with Microsoft's maker number",
          "1209:abc0": "Omzlo controller, or a display", "0904:1017": "Frank Audiodata, which brltty does not find by itself",
          "0f4e:9999": "something else from a braille maker"}


def udev(event):
    """The few parts of udev's language this file uses; anything else is an error."""
    env, tags = dict(event["ENV"]), set()
    for line in RULES.read_text().splitlines():
        if not line.strip() or line.startswith("#"):
            continue
        for part in re.split(r",\s*(?=[A-Z])", line):
            key, op, value = re.fullmatch(r'([A-Z]+(?:\{[^}]+\})?)(==|!=|\+=|=)"([^"]*)"', part).groups()
            value = re.sub(r"\$attr\{(\w+)\}", lambda m: event[f"ATTR{{{m[1]}}}"], value)
            name = key[4:-1] if key.startswith("ENV{") else None
            if op in ("==", "!="):
                now = env.get(name, "") if name else event.get(key, "")
                if (now in value.split("|")) != (op == "=="):
                    break
            elif name:
                env[name] = (env.get(name, "") + " " + value).strip() if op == "+=" else value
            elif (key, op) == ("TAG", "+="):
                tags.add(value)
            else:
                assert (key, op) in (("GROUP", "="), ("MODE", "=")), f"not allowed here: {part}"
                tags.add(f"{key}={value}")
    return env, tags


def plug(numbers, action="add", subsystem="usb", devtype="usb_device"):
    vendor, product = numbers.split(":")
    return udev({"ACTION": action, "SUBSYSTEM": subsystem, "ENV": {"DEVTYPE": devtype},
                 "ATTR{idVendor}": vendor, "ATTR{idProduct}": product})


class StartTest(unittest.TestCase):
    def test_a_braille_display_starts_brltty_for_its_maker(self):
        for numbers, name in DISPLAYS.items():
            with self.subTest(name):
                env, tags = plug(numbers)
                self.assertEqual(env.get("SYSTEMD_WANTS"), f"nizho-braille@{numbers[:4]}.service")
                self.assertEqual(env.get("SYSTEMD_ALIAS"), f"/nizho/braille/{numbers[:4]}")
                self.assertEqual(tags, {"systemd", "GROUP=brlapi", "MODE=0660"})

    def test_boards_and_shared_numbers_start_nothing(self):
        for numbers, name in OTHERS.items():
            with self.subTest(name):
                env, tags = plug(numbers)
                self.assertEqual((env, tags), ({"DEVTYPE": "usb_device"}, set()))

    def test_only_the_device_itself_and_only_when_it_is_there(self):
        for case in ({"action": "remove"}, {"devtype": "usb_interface"}, {"subsystem": "tty"}):
            with self.subTest(case):
                self.assertEqual(plug("1c71:c131", **case)[1], set())

    def test_only_these_five_makers(self):
        self.assertEqual(sorted(re.findall(r'ATTR\{idVendor\}=="([^"]*)"', RULES.read_text())), sorted(n[:4] for n in DISPLAYS))

    def test_udev_accepts_the_file(self):
        if not shutil.which("udevadm") or subprocess.run(["udevadm", "verify", "--help"], capture_output=True).returncode:
            self.skipTest("no udevadm verify here")
        r = subprocess.run(["udevadm", "verify", "--resolve-names=never", str(RULES)], capture_output=True, text=True)
        self.assertEqual(r.returncode, 0, r.stdout + r.stderr)


class SessionTest(unittest.TestCase):
    """nizho-braille-session with a stand-in gdbus that prints a line when told to, a stand-in busctl that answers from a
    file in the form busctl really prints, and a stand-in brltty."""
    OWNED = "The name org.freedesktop.login1 is owned by :1.7"
    GONE = "The name org.freedesktop.login1 does not have an owner"
    PERSON = {"Class": "user", "Type": "wayland", "LockedHint": False, "State": "active"}

    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.dir = Path(tmp.name)
        os.mkfifo(self.dir / "changes")
        # gdbus speaks the computer's language unless told otherwise.
        self.tool("gdbus", f'[ "$LC_ALL" = C ] || exit 1; exec cat "{self.dir}/changes"')
        self.tool("busctl", f'''case "$*" in *ActiveSession) f=seat;; *Class*Type*LockedHint*State) f=session;; esac
exec cat "{self.dir}/$f"''')
        self.tool("brltty", f'echo "$*" >> "{self.dir}/ran"; echo $$ > "{self.dir}/pid"; exec sleep 60')
        (self.dir / "seat").write_text('{"type":"(so)","data":["3","/org/freedesktop/login1/session/_33"]}\n')
        self.logind(**self.PERSON)

    def tool(self, name, text):
        (self.dir / name).write_text("#!/bin/sh\n" + text + "\n")
        (self.dir / name).chmod(0o755)

    def logind(self, **values):
        lines = [json.dumps({"type": "x", "data": v}) + "\n" for v in values.values()]
        (self.dir / "session").write_text("".join(lines))

    def start(self):
        self.process = subprocess.Popen([sys.executable, "-I", str(SESSION), str(self.dir / "brltty"), "--word"],
                                        env={"PATH": f"{self.dir}:/usr/bin:/bin"}, stderr=subprocess.PIPE, text=True)
        # Also for reading, so that this never waits for a reader.
        self.changes = open(os.open(self.dir / "changes", os.O_RDWR), "wb", buffering=0)
        self.addCleanup(self.end)
        self.announce(self.OWNED)

    def end(self):
        self.changes.close()
        self.process.communicate(timeout=10)

    def announce(self, line="something changed"):
        self.changes.write(line.encode() + b"\n")

    def runs(self):
        try:
            os.kill(int((self.dir / "pid").read_text()), 0)
            return True
        except (OSError, ValueError):
            return False

    def assertRuns(self, wanted):
        for _ in range(60):
            if self.runs() == wanted:
                break
            time.sleep(0.05)
        time.sleep(0.3)
        self.assertEqual(self.runs(), wanted)

    def test_it_runs_while_someone_uses_the_desktop_and_stops_when_it_locks(self):
        self.start()
        self.assertRuns(True)
        self.announce()
        self.assertRuns(True)
        for change in ({"LockedHint": True}, {"Class": "greeter"}, {"Type": "tty"}, {"State": "closing"}):
            with self.subTest(change):
                self.logind(**self.PERSON | change)
                self.announce()
                self.assertRuns(False)
                self.logind(**self.PERSON)
                self.announce()
                self.assertRuns(True)
        self.assertEqual((self.dir / "ran").read_text(), "--word\n" * 5)

    def test_plugged_in_at_the_sign_in_or_lock_screen_it_waits(self):
        for change in ({"LockedHint": True}, {"Class": "greeter"}, {"LockedHint": None}, {"LockedHint": "no"}):
            with self.subTest(change):
                self.logind(**self.PERSON | change)
                self.start()
                self.assertRuns(False)
                self.assertFalse((self.dir / "ran").exists())
                self.end()

    def test_no_answer_counts_as_locked(self):
        self.start()
        self.assertRuns(True)
        for answer in ("exit 1", "echo nonsense", "echo '{}'", "true", "echo '{\"data\": 1}'"):
            with self.subTest(answer):
                self.tool("busctl", answer)
                self.announce()
                self.assertRuns(False)

    def test_after_logind_was_gone_it_waits_for_the_next_lock(self):
        """logind does not keep LockedHint: started again behind a locked screen, it says "not locked"."""
        self.start()
        self.logind(**self.PERSON | {"LockedHint": True})
        self.announce()
        self.assertRuns(False)
        self.logind(**self.PERSON)
        self.announce(self.GONE + "\n" + self.OWNED)
        self.assertRuns(False)
        self.announce()
        self.assertRuns(False)
        self.logind(**self.PERSON | {"LockedHint": True})
        self.announce()
        self.assertRuns(False)
        # Another person's session, whose lock was not seen since.
        self.logind(**self.PERSON)
        seat = (self.dir / "seat").read_text()
        (self.dir / "seat").write_text(seat.replace("_33", "_34"))
        self.announce()
        self.assertRuns(False)
        (self.dir / "seat").write_text(seat)
        self.announce()
        self.assertRuns(True)
        self.announce(self.GONE)
        self.assertRuns(False)

    def test_started_before_logind_it_does_not_wait_for_a_lock(self):
        self.OWNED, owned = self.GONE, self.OWNED
        self.start()
        self.announce(owned)
        self.assertRuns(True)

    def test_it_ends_with_an_error_when_brltty_or_logind_goes_away(self):
        self.start()
        self.assertRuns(True)
        os.kill(int((self.dir / "pid").read_text()), 15)
        self.assertEqual(self.process.wait(5), 1)
        self.end()
        self.start()
        self.assertRuns(True)
        self.changes.close()
        self.assertEqual(self.process.wait(5), 1)
        self.assertFalse(self.runs())


class UnitTest(unittest.TestCase):
    def test_brltty_opens_that_makers_usb_device_only_and_stops_with_it(self):
        unit = UNIT.read_text().replace("\\\n", " ")
        command = re.search(r"^ExecStart=(.*)$", unit, re.M).group(1).split()
        self.assertEqual(command[:2], ["/usr/libexec/nizho-braille-session", "/usr/bin/brltty"])
        for word in ("--no-daemon", "--braille-device=usb:vendor=0x%i", "--screen-driver=no", "--speech-driver=no", "--api-parameters=auth=polkit,host=:0"):
            self.assertIn(word, command)
        self.assertIn("\nBindsTo=nizho-braille-%i.device\n", unit)
        self.assertIn("\nAfter=nizho-braille-%i.device\n", unit)
        self.assertNotIn("[Install]", unit)   # nothing starts it but a display

    def test_it_is_not_root_and_tries_are_limited(self):
        lines = UNIT.read_text().splitlines()
        for line in ("DynamicUser=yes", "User=brltty", "CapabilityBoundingSet=", "NoNewPrivileges=yes", "ProtectSystem=strict", "ProtectHome=yes",
                     "DevicePolicy=closed", "DeviceAllow=char-usb_device rw", "StartLimitIntervalSec=300", "StartLimitBurst=5"):
            self.assertIn(line, lines)
        self.assertNotIn("+/", UNIT.read_text())   # no step with more rights
        self.assertIn("\nD! /var/lib/BrlAPI 1777 root root -\n", (ROOT / "system/tmpfiles/nizho-braille.conf").read_text())

    def test_a_person_who_switched_brltty_on_keeps_that(self):
        line = re.search(r"(?m)^ExecCondition=/bin/sh -c '(.*)'$", UNIT.read_text()).group(1)
        for enabled, active, starts in ((1, 1, True), (0, 1, False), (1, 0, False), (0, 0, False)):
            fake = f'systemctl() {{ case "$*" in *is-enabled*) return {enabled};; *is-active*) return {active};; esac; }}; '
            self.assertEqual(subprocess.run(["sh", "-c", fake + line]).returncode == 0, starts)

    def test_it_is_in_the_image(self):
        text = (ROOT / "Containerfile").read_text()
        self.assertIn("COPY system/udev/72-nizho-braille.rules /usr/lib/udev/rules.d/72-nizho-braille.rules\n", text)
        self.assertIn("COPY system/systemd/nizho-braille@.service /usr/lib/systemd/system/nizho-braille@.service\n", text)
        self.assertIn("COPY system/tmpfiles/nizho-braille.conf /usr/lib/tmpfiles.d/nizho-braille.conf\n", text)
        self.assertIn("COPY --chmod=755 system/nizho-braille-session /usr/libexec/nizho-braille-session\n", text)


if __name__ == "__main__":
    unittest.main()
