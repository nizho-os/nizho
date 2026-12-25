#!/usr/bin/env python3
"""Check the lock screen defaults the image is built with, offline.

    python3 -I scripts/test-lock-screen.py

Runs the build's own lines for /etc/xdg/kscreenlockerrc on a temporary file. The second test asks
KDE's own config tools and is skipped where they are missing.
"""
import os
import re
import shutil
import subprocess
import tempfile
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent


class LockScreenTest(unittest.TestCase):
    """The defaults the image build appends to /etc/xdg/kscreenlockerrc."""

    def lock_screen_defaults(self, fedora=""):
        """What the image's build steps leave in /etc/xdg/kscreenlockerrc, starting from Fedora's file."""
        text = (ROOT / "Containerfile").read_text()
        steps = re.findall(r"^RUN (printf '[^']*' >+ /etc/xdg/kscreenlockerrc)$", text, re.M)
        # Every mention that writes is one of these steps, so nothing later can replace the file.
        self.assertEqual(len(steps), len(re.findall(r"^[^#\n]*/etc/xdg/kscreenlockerrc", text, re.M)))
        file = Path(self.enterContext(tempfile.TemporaryDirectory(prefix="nizho-lock-"))) / "kscreenlockerrc"
        file.write_text(fedora)
        for step in steps:
            subprocess.run(["sh", "-ec", step.replace("/etc/xdg/kscreenlockerrc", '"$1"'), "sh", str(file)], check=True)
        return file

    def test_the_lock_screen_shows_no_music_by_default(self):
        """Plasma's default shows title and artist of what plays to anyone at the locked screen."""
        written = self.lock_screen_defaults("[Greeter]\nTheme=fedora\n").read_text()
        # each group once, with its own key under it, and Fedora's lines still there
        for group, line in (("[Greeter]", "Theme=fedora"), ("[Greeter][LnF][General]", "showMediaControls=false")):
            self.assertEqual(re.findall(rf"^{re.escape(group)}\n(.*)$", written, re.M), [line])
        # Nizho writes the account's own file too. That one must not turn them on.
        self.assertNotIn("showMediaControls", (ROOT / "system" / "nizho-apply-look").read_text())

    @unittest.skipUnless(shutil.which("kreadconfig6") and shutil.which("kwriteconfig6"), "KDE's config tools are not here")
    def test_the_lock_screen_default_holds_until_the_person_changes_it(self):
        defaults = self.lock_screen_defaults()
        own = Path(self.enterContext(tempfile.TemporaryDirectory(prefix="nizho-lock-home-")))
        env = dict(os.environ, HOME=str(own), XDG_CONFIG_HOME=str(own), XDG_CONFIG_DIRS=str(defaults.parent), QT_QPA_PLATFORM="offscreen")

        def kde(tool, groups, key, *more):
            args = [x for g in groups for x in ("--group", g)]
            return subprocess.run([tool, "--file", "kscreenlockerrc", *args, "--key", key, *more], env=env, check=True,
                                  capture_output=True, text=True).stdout.strip()

        media = (("Greeter", "LnF", "General"), "showMediaControls")
        # as nizho-apply-look writes the wallpaper
        kde("kwriteconfig6", ("Greeter", "Wallpaper", "org.kde.image", "General"), "Image", "/x.png")
        self.assertEqual(kde("kreadconfig6", *media, "--default", "unset"), "false")
        kde("kwriteconfig6", *media, "--type", "bool", "true")
        self.assertEqual(kde("kreadconfig6", *media), "true")


if __name__ == "__main__":
    unittest.main()
