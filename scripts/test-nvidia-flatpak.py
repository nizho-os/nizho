#!/usr/bin/env python3
"""nvidia/nizho-nvidia-flatpak with a fake flatpak and nmcli; downloads nothing.

    python3 -I scripts/test-nvidia-flatpak.py
"""
import shutil
import subprocess
import tempfile
import unittest
from pathlib import Path

SCRIPT = Path(__file__).resolve().parent.parent / "nvidia" / "nizho-nvidia-flatpak"

FLATPAK = r"""#!/bin/sh
echo "$*" >> "$TEST_DIR/calls"
case "$*" in
    "list --app"*) cat "$TEST_DIR/apps" ;;
    "list --runtime"*) cat "$TEST_DIR/system" "$TEST_DIR/user" ;;
    "list --user --runtime"*) cat "$TEST_DIR/user" ;;
esac
"""
NMCLI = '#!/bin/sh\necho "GENERAL.METERED:${TEST_METERED:-no}"\n'
GL = "org.freedesktop.Platform.GL.nvidia-620-85-02"
GL32 = "org.freedesktop.Platform.GL32.nvidia-620-85-02"


def run(apps=("org.videolan.VLC",), system=(), user=(), version="620.85.02", metered="no"):
    with tempfile.TemporaryDirectory(prefix="nizho-nvfp-") as tmp:
        d = Path(tmp)
        (d / "bin").mkdir()
        for name, body in (("flatpak", FLATPAK), ("nmcli", NMCLI)):
            (d / "bin" / name).write_text(body)
            (d / "bin" / name).chmod(0o755)
        for tool in ("sh", "cat", "grep", "tr"):
            (d / "bin" / tool).symlink_to(shutil.which(tool))
        for name, lines in (("apps", apps), ("system", system), ("user", user)):
            (d / name).write_text("".join(line + "\n" for line in lines))
        (d / "calls").touch()
        if version is not None:
            (d / "version").write_text(version + "\n")
        env = {"PATH": str(d / "bin"), "TEST_DIR": str(d), "TEST_METERED": metered,
               "NIZHO_NVIDIA_VERSION_FILE": str(d / "version"), "NIZHO_NVIDIA_REMOTE_FILE": "/r.flatpakrepo"}
        r = subprocess.run([str(d / "bin" / "sh"), str(SCRIPT)], env=env, capture_output=True, text=True, timeout=20)
        calls = (d / "calls").read_text().splitlines()
        return r, [c for c in calls if c.split()[0] in ("install", "uninstall", "remote-add")]


class FlatpakGlTest(unittest.TestCase):
    def test_installs_both_extensions_for_this_driver(self):
        r, changes = run()
        self.assertEqual(r.returncode, 0, r.stderr)
        self.assertEqual(changes, ["remote-add --user --if-not-exists flathub /r.flatpakrepo",
                                   f"install --user -y --noninteractive flathub {GL}//1.4 {GL32}//1.4"])

    def test_nothing_without_a_driver_or_apps_or_on_a_metered_network(self):
        for kwargs in ({"version": None}, {"version": "junk"}, {"apps": ()}, {"metered": "yes"},
                       {"metered": "guess-yes"}):
            r, changes = run(**kwargs)
            self.assertEqual((r.returncode, changes), (0, []), kwargs)

    def test_present_extensions_are_left_alone(self):
        self.assertEqual(run(system=(GL,), user=(GL32,))[1], [])

    def test_only_old_nvidia_copies_of_this_account_are_removed(self):
        old = "org.freedesktop.Platform.GL.nvidia-610-57-04"
        r, changes = run(user=(GL, GL32, old, "org.freedesktop.Platform.GL.default", "org.kde.Platform"),
                         system=("org.freedesktop.Platform.GL.nvidia-595-58-03",))
        self.assertEqual(r.returncode, 0, r.stderr)
        self.assertEqual(changes, [f"uninstall --user -y --noninteractive {old}"])


if __name__ == "__main__":
    unittest.main()
