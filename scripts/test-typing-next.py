#!/usr/bin/env python3
"""A typing choice must survive signing out: a running fcitx5 writes its old profile back when it exits.

Needs KConfig's kwriteconfig6. The test with a real fcitx5 also needs fcitx5, fcitx5-m17n, busctl and
dbus-run-session; it uses its own bus and folders, and is skipped without them.
Run: python3 -I scripts/test-typing-next.py
"""

import os
from pathlib import Path
import shutil
import subprocess
import tempfile
import unittest

ROOT = Path(__file__).resolve().parents[1]
HELPER = ROOT / "system/nizho-typing"
SIGN_IN = ROOT / "system/plasma-env/nizho-typing.sh"
BUS = """<!DOCTYPE busconfig PUBLIC "-//freedesktop//DTD D-Bus Bus Configuration 1.0//EN" "http://www.freedesktop.org/standards/dbus/1.0/busconfig.dtd">
<busconfig><type>session</type><listen>unix:tmpdir=/tmp</listen><policy context="default"><allow send_destination="*" eavesdrop="true"/><allow eavesdrop="true"/><allow own="*"/></policy></busconfig>
"""


class Base(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory(prefix="nizho-typing-next-")
        self.addCleanup(temp.cleanup)
        self.dir = Path(temp.name)
        self.conf = self.dir / "config"
        self.conf.mkdir()
        (self.dir / "run").mkdir(mode=0o700)
        self.next = self.conf / "nizho/typing-next"
        self.env = {"PATH": "/usr/bin:/bin", "HOME": str(self.dir), "XDG_CONFIG_HOME": str(self.conf),
                    "XDG_RUNTIME_DIR": str(self.dir / "run"), "XDG_DATA_HOME": str(self.dir / "data"), "LANG": "C.UTF-8"}

    def helper(self, *args):
        return subprocess.run(["bash", str(HELPER), *args], env=self.env, capture_output=True, text=True, timeout=20)

    def profile(self):
        return (self.conf / "fcitx5/profile").read_text()


class NextSignIn(Base):
    def sign_in(self):
        # The script is sourced by Plasma; it calls /usr/bin/nizho-typing, pointed here at this copy.
        script = SIGN_IN.read_text().replace("/usr/bin/nizho-typing", f'bash "{HELPER}"')
        r = subprocess.run(["sh", "-c", script + "\necho shell-still-here"], env=self.env,
                           capture_output=True, text=True, timeout=20)
        self.assertEqual(r.stdout, "shell-still-here\n", r.stderr)

    def test_the_choice_is_written_again_once(self):
        self.assertEqual(self.helper("hi-sound").returncode, 0)
        self.assertEqual(self.next.read_text(), "hi-sound\n")
        (self.conf / "fcitx5/profile").write_text("what fcitx5 wrote back\n")
        self.sign_in()
        self.assertIn("DefaultIM=m17n_hi_itrans", self.profile())
        self.assertFalse(self.next.exists())
        (self.conf / "fcitx5/profile").write_text("changed in fcitx5's own tool\n")
        self.sign_in()
        self.assertEqual(self.profile(), "changed in fcitx5's own tool\n")

    def test_off_is_kept_too(self):
        self.helper("ta-sound")
        self.helper("off")
        self.assertEqual(self.next.read_text(), "off\n")
        self.sign_in()
        self.assertFalse(self.next.exists())
        self.assertNotIn("fcitx5", (self.conf / "kwinrc").read_text())

    def test_a_failed_choice_is_not_repeated(self):
        (self.conf / "fcitx5").write_text("a file where the folder belongs")
        self.assertNotEqual(self.helper("ta-sound").returncode, 0)
        self.assertFalse(self.next.exists())

    def test_nothing_waiting_does_nothing(self):
        self.sign_in()
        self.assertEqual(self.helper("again").returncode, 0)
        self.assertEqual(list(self.conf.iterdir()), [])

    def test_a_damaged_note_changes_nothing(self):
        self.next.parent.mkdir()
        self.next.write_text("ta-sound; rm -rf x\n")
        self.sign_in()
        self.assertFalse((self.conf / "kwinrc").exists())
        self.assertFalse((self.conf / "fcitx5").exists())


FCITX = all(shutil.which(c) for c in ("fcitx5", "busctl", "dbus-run-session")) and any(
    Path(d, "fcitx5/libm17n.so").exists() for d in ("/usr/lib64", "/usr/lib", "/usr/lib/x86_64-linux-gnu"))


@unittest.skipUnless(FCITX, "fcitx5 with m17n is not installed")
class RealFcitx5(Base):
    def test_it_rewrites_the_profile_on_exit_and_sign_in_puts_the_choice_back(self):
        self.assertEqual(self.helper("ta-tamil99").returncode, 0)
        (self.dir / "bus.conf").write_text(BUS)
        session = f"""
            fcitx5 --disable=wayland,waylandim,xcb,xim,ibusfrontend,fcitx4frontend,notificationitem,kimpanel,classicui >'{self.dir}/log' 2>&1 & pid=$!
            for i in $(seq 100); do
                busctl --user --auto-start=no call org.fcitx.Fcitx5 /controller org.fcitx.Fcitx.Controller1 InputMethodGroupInfo s Default && break
                sleep .1
            done
            bash '{HELPER}' hi-sound
            busctl --user --auto-start=no call org.fcitx.Fcitx5 /controller org.fcitx.Fcitx.Controller1 InputMethodGroupInfo s Default
            kill -TERM $pid; wait $pid
        """
        r = subprocess.run(["dbus-run-session", f"--config-file={self.dir}/bus.conf", "--", "bash", "-c", session],
                           env=self.env, capture_output=True, text=True, timeout=60)
        before, after = [l for l in r.stdout.splitlines() if l.startswith("sa(ss)")]
        self.assertEqual(before, after, "the running fcitx5 keeps what it loaded")
        self.assertIn("m17n_ta_tamil99", after)
        self.assertIn("m17n_ta_tamil99", self.profile(), "if this fails, fcitx5 no longer writes back")
        self.assertEqual(self.helper("again").returncode, 0)
        self.assertIn("DefaultIM=m17n_hi_itrans", self.profile())


if __name__ == "__main__":
    unittest.main()
