#!/usr/bin/env python3
"""Run nizho-braille-key in a pretend root, and read the image steps that go with it.

Needs no root and touches nothing outside a temporary folder. The keys are made up here.
Run: python3 -I scripts/test-braille-key.py
"""

import grp
import os
import re
import shutil
import subprocess
import tempfile
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
SCRIPT = ROOT / "system" / "nizho-braille-key"
UNIT = ROOT / "system/systemd/nizho-braille-key.service"
SHARED = b"0123456789abcdef0123456789abcdef\n"
# A second group of this account when it has one, so that the group really changes. The image uses brlapi. In a closed
# box (bubblewrap, some containers) the other groups all read as the overflow group, which nobody may give a file to.
NOT_MAPPED = int(Path("/proc/sys/kernel/overflowgid").read_text())
GID = next((g for g in os.getgroups() if g not in (os.getgid(), NOT_MAPPED)), os.getgid())


class Case(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name) / "root"
        self.tools = Path(tmp.name) / "tools"
        self.tools.mkdir()
        (self.root / "etc").mkdir(parents=True)
        self.key = self.root / "etc/brlapi.key"

    def tool(self, name, text):
        path = self.tools / name
        path.write_text("#!/bin/sh\n" + text + "\n")
        path.chmod(0o755)

    def run_script(self, group=None):
        env = {"PATH": f"{self.tools}:{os.environ['PATH']}", "NIZHO_ROOT": str(self.root),
               "NIZHO_BRAILLE_GROUP": group or grp.getgrgid(GID).gr_name, "REAL_PATH": os.environ["PATH"]}
        # umask 0: the script may not count on a careful one.
        r = subprocess.run(["sh", str(SCRIPT)], env=env, capture_output=True, text=True, preexec_fn=lambda: os.umask(0))
        self.assertEqual(r.returncode, 0, r.stderr)
        self.assertEqual(r.stdout, "")
        left = [n for n in os.listdir(self.root / "etc") if n not in ("brlapi.key", "elsewhere")]
        self.assertEqual(left, [], "something was left behind in /etc")
        return r.stderr

    def assertOwnKey(self):
        self.assertRegex(self.key.read_bytes(), rb"\A[0-9a-f]{32}\n\Z")
        self.assertNotEqual(self.key.read_bytes(), SHARED)
        st = self.key.lstat()
        self.assertEqual(oct(st.st_mode), oct(0o100640))
        self.assertEqual(st.st_gid, GID)

    def assertOneWarning(self, err):
        self.assertEqual(len(err.splitlines()), 1, err)
        self.assertTrue(err.startswith("<4>nizho-braille-key: "), err)

    def old_version(self, content=SHARED, name="default/deploy/aa11.0"):
        d = self.root / "ostree/deploy" / name / "usr/etc"
        d.mkdir(parents=True)
        (d / "brlapi.key").write_bytes(content)


class MakeTest(Case):
    def test_a_missing_key_is_made_and_the_next_start_keeps_it(self):
        self.run_script()
        self.assertOwnKey()
        first = self.key.read_bytes()
        self.assertEqual(self.run_script(), "")
        self.assertEqual(self.key.read_bytes(), first)

    def test_two_computers_get_different_keys(self):
        self.run_script()
        first = self.key.read_bytes()
        self.key.unlink()
        self.run_script()
        self.assertNotEqual(self.key.read_bytes(), first)

    def test_nobody_else_can_read_it_at_any_moment(self):
        # Each step that touches the file first writes down the name, the mode and whether it holds a key yet.
        note = 'for f in "$NIZHO_ROOT"/etc/.??* "$NIZHO_ROOT"/etc/*; do [ -f "$f" ] && stat -c "%a %G %n" "$f" >> "$NIZHO_ROOT/log"; done'
        for name in ("chgrp", "chmod", "sync", "ln", "mv", "rm"):
            self.tool(name, f'PATH=$REAL_PATH; export PATH\n{note}\nexec {name} "$@"')
        self.run_script()
        self.assertOwnKey()
        group = grp.getgrgid(GID).gr_name
        lines = (self.root / "log").read_text().splitlines()
        self.assertGreater(len(lines), 3)
        for line in lines:
            mode, owner, name = line.split(" ", 2)
            self.assertIn(mode, ("600", "640"), line)
            if mode == "640":
                self.assertEqual(owner, group, line)
            if name.endswith("/brlapi.key"):
                self.assertEqual(mode, "640", line)

    def test_a_leftover_from_a_power_cut_is_no_problem(self):
        self.run_script()
        text = SCRIPT.read_text()
        new = re.search(r"^new=(.*)$", text, re.M).group(1).replace("$root", str(self.root))
        self.key.unlink()
        Path(new).write_bytes(b"half")
        Path(new).chmod(0o644)
        self.run_script()
        self.assertOwnKey()


class KeepTest(Case):
    def test_a_persons_own_key_stays_as_it_is(self):
        self.old_version()
        for own in (b"mine\n", b"correct horse battery staple", b"\0\x01\0" * 10 + b"\xff", b"x"):
            for mode in (0o600, 0o640, 0o644):
                self.key.write_bytes(own)
                self.key.chmod(mode)
                before = self.key.stat()
                said = self.run_script()
                if mode == 0o644:
                    self.assertOneWarning(said)
                    self.assertIn("every account on this computer", said)
                else:
                    self.assertEqual(said, "")
                self.assertEqual(self.key.read_bytes(), own)
                after = self.key.stat()
                self.assertEqual((before.st_ino, before.st_mode, before.st_gid, before.st_mtime_ns),
                                 (after.st_ino, after.st_mode, after.st_gid, after.st_mtime_ns))

    def test_a_link_to_a_real_key_stays(self):
        (self.root / "etc/elsewhere").write_bytes(b"mine\n")
        (self.root / "etc/elsewhere").chmod(0o640)
        self.key.symlink_to("elsewhere")
        self.assertEqual(self.run_script(), "")
        self.assertEqual(os.readlink(self.key), "elsewhere")

    def test_a_key_made_at_the_same_moment_is_not_overwritten(self):
        self.tool("ln", 'printf "theirs\\n" > "$NIZHO_ROOT/etc/brlapi.key"; PATH=$REAL_PATH exec ln "$@"')
        self.assertEqual(self.run_script(), "")
        self.assertEqual(self.key.read_bytes(), b"theirs\n")


class RepairTest(Case):
    def test_an_empty_or_blank_file_is_replaced(self):
        for broken in (b"", b"\n", b"  \t\r\n\n", b"\0" * 33):
            with self.subTest(broken=broken):
                self.key.write_bytes(broken)
                self.key.chmod(0o644)
                self.assertIn("nizho-braille-key: ", self.run_script())
                self.assertOwnKey()

    def test_a_file_that_cannot_be_read_is_left_alone(self):
        self.key.write_bytes(b"mine\n")
        self.tool("grep", "exit 2")
        self.assertOneWarning(self.run_script())
        self.assertEqual(self.key.read_bytes(), b"mine\n")


class UpdateTest(Case):
    """An update takes the old image's key away when nobody changed the file (ostree's /etc merge). When only its
    owner or mode was changed, ostree carries it over with the old image's content: that is still the shared key."""

    def test_the_old_images_key_is_replaced_once(self):
        self.old_version(b"another image\n", "default/deploy/bb22.0")
        self.old_version()
        self.key.write_bytes(SHARED)
        self.key.chmod(0o600)
        self.assertIn("every computer", self.run_script())
        self.assertOwnKey()
        first = self.key.read_bytes()
        self.assertEqual(self.run_script(), "")
        self.assertEqual(self.key.read_bytes(), first)

    def test_the_old_version_keeps_its_own_file(self):
        self.old_version()
        own_etc = self.root / "ostree/deploy/default/deploy/aa11.0/etc"
        own_etc.mkdir()
        (own_etc / "brlapi.key").write_bytes(SHARED)
        self.run_script()
        self.assertEqual((own_etc / "brlapi.key").read_bytes(), SHARED)
        self.assertEqual((own_etc.parent / "usr/etc/brlapi.key").read_bytes(), SHARED)


class CannotTest(Case):
    """Braille goes on without the key; the reason is one line in the journal."""

    def test_no_group(self):
        self.assertOneWarning(self.run_script(group="no-such-group-here"))
        self.assertFalse(self.key.exists())

    def test_no_random_tool(self):
        for text in ("exit 1", "echo short", "true"):
            self.tool("mcookie", text)
            self.assertOneWarning(self.run_script())
            self.assertFalse(self.key.exists())

    def test_etc_cannot_be_written(self):
        if os.geteuid() == 0:
            self.skipTest("root writes everywhere")
        (self.root / "etc").chmod(0o555)
        self.addCleanup((self.root / "etc").chmod, 0o755)
        self.assertOneWarning(self.run_script())
        self.assertFalse(self.key.exists())

    def test_a_folder_or_a_link_to_nowhere_is_left_alone(self):
        self.key.mkdir()
        self.assertOneWarning(self.run_script())
        self.assertTrue(self.key.is_dir())
        self.key.rmdir()
        self.key.symlink_to("nowhere")
        self.assertOneWarning(self.run_script())
        self.assertEqual(os.readlink(self.key), "nowhere")

    def test_a_failed_repair_keeps_the_file(self):
        self.key.write_bytes(b"")
        self.assertOneWarning(self.run_script(group="no-such-group-here"))
        self.assertTrue(self.key.exists())

    def test_a_shared_key_that_stays_in_use_is_said(self):
        self.old_version()
        self.key.write_bytes(SHARED)
        for name in ("chgrp", "sync", "mcookie", "mv"):
            with self.subTest(fails=name):
                self.tool(name, "exit 1")
                said = self.run_script()
                (self.tools / name).unlink()
                self.assertOneWarning(said)
                self.assertEqual(self.key.read_bytes(), SHARED)
                self.assertIn("the old key, the same on every computer, is still in use", said)
                self.assertIn("tries again at the next start", said)
                self.assertNotIn("without it", said)
        self.assertIn("replaced", self.run_script())
        self.assertOwnKey()


class ImageTest(unittest.TestCase):
    def setUp(self):
        text = (ROOT / "Containerfile").read_text()
        self.text = text
        final = text[text.rindex("\nFROM ") + 1:]
        # Whole instructions of the last stage, comments left out.
        lines = [line for line in final.splitlines() if not line.lstrip().startswith("#")]
        self.steps = [s for s in re.split(r"(?<!\\)\n(?=[A-Z]+ )", "\n".join(lines)) if s.strip()]

    @staticmethod
    def packages(step):
        return re.search(r"\b(dnf|dnf5|rpm-ostree|microdnf)\b[^&;|]*\b(install|upgrade|update|reinstall|distro-sync|swap)\b|\brpm\b[^&;|]* -(i|U|F)", step)

    def test_the_key_goes_after_the_last_package_and_the_last_step_checks(self):
        removed = [i for i, s in enumerate(self.steps) if re.search(r"rm -f /etc/brlapi\.key(?!\S)", s)]
        self.assertEqual(len(removed), 1)
        self.assertGreater(removed[0], max(i for i, s in enumerate(self.steps) if self.packages(s)))
        check = next(line for line in self.steps[-1].splitlines() if "/etc/brlapi.key" in line)
        self.assertNotIn("rm ", check)
        self.assertIn("exit 1", check)
        # Run the line itself: it passes without the file and stops the build with it, also for a dangling link.
        with tempfile.TemporaryDirectory() as d:
            key = Path(d) / "brlapi.key"
            line = check.strip().removesuffix("\\").strip().removesuffix("&&").replace("/etc/brlapi.key", str(key))
            run = lambda: subprocess.run(["sh", "-c", line], capture_output=True).returncode
            self.assertEqual(run(), 0)
            key.symlink_to("nowhere")
            self.assertEqual(run(), 1)
            key.unlink()
            key.write_text("x")
            self.assertEqual(run(), 1)

    def test_the_live_image_checks_too(self):
        live = (ROOT / "system/installer/live/Containerfile").read_text()
        self.assertGreater(live.index("test ! -e /etc/brlapi.key"), live.rindex("dnf install"))

    def test_the_service_is_in_the_image_and_on(self):
        self.assertIn("COPY --chmod=755 system/nizho-braille-key /usr/libexec/nizho-braille-key", self.text)
        self.assertIn("COPY system/systemd/nizho-braille-key.service /usr/lib/systemd/system/nizho-braille-key.service", self.text)
        self.assertRegex(self.text, r"systemctl enable [^\n]*nizho-braille-key\.service")

    def test_the_service_runs_first_and_holds_nothing_up(self):
        unit = UNIT.read_text()
        before = re.search(r"^Before=(.*)$", unit, re.M).group(1).split()
        self.assertIn("brltty.service", before)
        self.assertIn("display-manager.service", before)
        self.assertIn("ExecStart=/usr/libexec/nizho-braille-key\n", unit)
        self.assertRegex(unit, r"(?m)^TimeoutStartSec=\d+s$")
        # Wants, never Requires: brltty starts also when this fails.
        self.assertRegex(unit, r"(?m)^WantedBy=multi-user.target brltty.service$")
        self.assertNotIn("Required", unit)
        if shutil.which("systemd-analyze"):
            with tempfile.TemporaryDirectory() as d:
                copy = Path(d) / UNIT.name
                copy.write_text(unit.replace("/usr/libexec/nizho-braille-key", "/bin/true"))
                r = subprocess.run(["systemd-analyze", "verify", "--man=no", "--recursive-errors=no", str(copy)],
                                   capture_output=True, text=True)
                self.assertEqual((r.returncode, r.stderr), (0, ""))

    def test_the_group_is_the_packages(self):
        self.assertIn("group=${NIZHO_BRAILLE_GROUP:-brlapi}", SCRIPT.read_text())


if __name__ == "__main__":
    unittest.main()
