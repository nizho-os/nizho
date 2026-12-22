#!/usr/bin/env python3
"""Check the Tamil by-sound table and the nizho-typing helper.

The words go through the real m17n library. Needs m17n-lib, m17n-db and KConfig's kwriteconfig6.
Run: python3 -I scripts/test-tamil-typing.py
"""

import ctypes
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import unittest

ROOT = Path(__file__).resolve().parents[1]
TABLE = ROOT / "system/typing/ta-nizho.mim"
HELPER = ROOT / "system/nizho-typing"
STARTER = "/usr/share/applications/fcitx5-wayland-launcher.desktop"

WORDS = {
    "vanakkam": "வணக்கம்", "vaNakkam": "வணக்கம்", "nandri": "நன்றி", "thamizh": "தமிழ்", "tamil": "தமிழ்",
    "tamilnaadu": "தமிழ்நாடு", "thamizhnaattil": "தமிழ்நாட்டில்", "thambi": "தம்பி", "thanneer": "தண்ணீர்",
    "thandanai": "தண்டனை", "thanimai": "தனிமை", "vanam": "வனம்", "neengal": "நீங்கள்", "neengalum": "நீங்களும்",
    "avargal": "அவர்கள்", "naaL": "நாள்", "veettukku": "வீட்டுக்கு", "paattu": "பாட்டு", "paththu": "பத்து",
    "patthu": "பத்து", "kaatru": "காற்று", "kaattru": "காற்று", "vetri": "வெற்றி", "endru": "என்று",
    "vandhaan": "வந்தான்", "vaanga": "வாங்க", "sangam": "சங்கம்", "oor": "ஊர்", "pEsu": "பேசு", "pOnEn": "போனேன்",
    "maram": "மரம்", "maRam": "மறம்", "akqthu": "அக்ஃது",
    "eppadi irukkeenga": "எப்படி இருக்கீங்க", "naan veettukku varugiREn": "நான் வீட்டுக்கு வருகிறேன்",
    "nalla naaL, 12": "நல்ல நாள், 12",
}


class M17n:
    """Types text through an m17n input method, as ibus-m17n and fcitx5-m17n do."""

    def __init__(self, language, name):
        core, gui = ctypes.CDLL("libm17n-core.so.0"), ctypes.CDLL("libm17n.so.0")
        ptr, text, num = ctypes.c_void_p, ctypes.c_char_p, ctypes.c_int
        for lib, fn, result, args in (
            (gui, "minput_open_im", ptr, [ptr, ptr, ptr]), (gui, "minput_create_ic", ptr, [ptr, ptr]),
            (gui, "minput_filter", num, [ptr, ptr, ptr]), (gui, "minput_lookup", num, [ptr, ptr, ptr, ptr]),
            (core, "msymbol", ptr, [text]), (core, "mtext", ptr, []), (core, "mtext_cat_char", ptr, [ptr, num]),
            (core, "mtext_len", num, [ptr]), (core, "mtext_ref_char", num, [ptr, num]),
        ):
            f = getattr(lib, fn)
            f.restype, f.argtypes = result, args
        core.m17n_init_core()
        gui.m17n_init()
        self.core, self.gui = core, gui
        self.method = gui.minput_open_im(core.msymbol(language.encode()), core.msymbol(name.encode()), None)

    def type(self, text):
        context, out = self.gui.minput_create_ic(self.method, None), self.core.mtext()
        for char in text + "\n":
            key = self.core.msymbol({" ": b"space", "\n": b"Return"}.get(char, char.encode()))
            if self.gui.minput_filter(context, key, None):
                continue
            if self.gui.minput_lookup(context, key, None, out):
                self.core.mtext_cat_char(out, ord(char))
        return "".join(chr(self.core.mtext_ref_char(out, i)) for i in range(self.core.mtext_len(out))).rstrip("\n")


class TableTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        # m17n reads extra tables from M17NDIR. It is set before the library is loaded.
        cls.dir = tempfile.TemporaryDirectory(prefix="nizho-m17n-")
        cls.addClassCleanup(cls.dir.cleanup)
        shutil.copy(TABLE, cls.dir.name)
        os.environ["M17NDIR"] = cls.dir.name
        cls.tamil = M17n("ta", "nizho")

    def test_the_table_is_what_the_generator_writes(self):
        made = subprocess.run([sys.executable, "-I", str(ROOT / "system/typing/make-ta-nizho.py")],
                              capture_output=True, text=True, check=True, timeout=60).stdout
        self.assertEqual(TABLE.read_text(), made)

    def test_the_method_opens(self):
        self.assertTrue(self.tamil.method)

    def test_common_words(self):
        for latin, tamil in WORDS.items():
            with self.subTest(latin):
                self.assertEqual(self.tamil.type(latin), tamil)

    def test_no_english_letter_is_left_behind(self):
        # A beginning of a longer spelling once came out as typed: "veettukku" gave "வீttஉக்கு".
        for latin in (line.split('"')[1] for line in TABLE.read_text().splitlines() if line.startswith('  ("')):
            result = self.tamil.type(latin)
            self.assertFalse(any(c.isascii() and c.isalpha() for c in result), f"{latin} gives {result}")


class HelperTests(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory(prefix="nizho-typing-")
        self.addCleanup(temp.cleanup)
        self.conf = Path(temp.name)

    def run_helper(self, *args):
        return subprocess.run(["bash", str(HELPER), *args], text=True, capture_output=True, timeout=20,
                              env={"PATH": "/usr/bin:/bin", "HOME": str(self.conf), "XDG_CONFIG_HOME": str(self.conf)})

    def method(self):
        return subprocess.run(["kreadconfig6", "--file", str(self.conf / "kwinrc"), "--group", "Wayland", "--key", "InputMethod"],
                              text=True, capture_output=True).stdout.strip()

    def test_each_choice_keeps_the_normal_keyboard_first(self):
        for choice, name in (("ta-sound", "m17n_ta_nizho"), ("ta-tamil99", "m17n_ta_tamil99"),
                             ("hi-sound", "m17n_hi_itrans"), ("hi-inscript", "m17n_hi_inscript2")):
            with self.subTest(choice):
                result = self.run_helper(choice)
                self.assertEqual(result.returncode, 0, result.stderr)
                profile = (self.conf / "fcitx5/profile").read_text()
                self.assertLess(profile.index("Name=keyboard-us"), profile.index(f"Name={name}"))
                self.assertEqual(self.method(), STARTER)

    def test_the_users_own_layout_stays_the_normal_keyboard(self):
        (self.conf / "kxkbrc").write_text("[Layout]\nLayoutList=de,us\nUse=true\n")
        self.run_helper("ta-sound")
        self.assertIn("Name=keyboard-de\n", (self.conf / "fcitx5/profile").read_text())

    def test_off_undoes_only_our_own_setting(self):
        self.run_helper("ta-sound")
        self.assertEqual(self.run_helper("off").returncode, 0)
        self.assertEqual(self.method(), "")
        (self.conf / "kwinrc").write_text("[Wayland]\nInputMethod=/usr/share/applications/other.desktop\n")
        self.run_helper("off")
        self.assertEqual(self.method(), "/usr/share/applications/other.desktop")

    def test_a_wrong_choice_changes_nothing(self):
        for bad in ((), ("ta",), ("ta-sound;x",)):
            self.assertEqual(self.run_helper(*bad).returncode, 2)
        self.assertEqual(list(self.conf.iterdir()), [])


BOX = """import QtQuick
import QtQuick.Window
Window {
    width: 320; height: 120; visible: true
    TextInput { id: box; anchors.fill: parent; echoMode: TextInput.Password; focus: true }
    onActiveChanged: if (active) box.forceActiveFocus()
}
"""
BUS = """<busconfig><type>session</type><listen>unix:tmpdir=/tmp</listen><auth>EXTERNAL</auth>
<policy context="default"><allow send_destination="*" eavesdrop="true"/><allow eavesdrop="true"/><allow own="*"/></policy>
</busconfig>
"""
# One hidden desktop of its own: KWin without a screen, on a session bus and a runtime folder that
# belong to the test. $1 is the folder, $2 the environment file the helper wrote (may be missing).
HIDDEN = """
kwin_wayland --virtual --socket wl-test --no-lockscreen --no-global-shortcuts --no-kactivities >"$1/kwin.log" 2>&1 &
kwin=$!
for _ in $(seq 100); do [ -S "$XDG_RUNTIME_DIR/wl-test" ] && break; sleep 0.1; done
[ -f "$2" ] && export $(cat "$2")
WAYLAND_DISPLAY=wl-test QT_QPA_PLATFORM=wayland WAYLAND_DEBUG=client qml6 "$1/box.qml" >"$1/box.log" 2>&1 &
box=$!
sleep 4
kill $box; wait $box 2>/dev/null
kill $kwin; wait $kwin 2>/dev/null
exit 0
"""


class AdminPromptTests(unittest.TestCase):
    """KDE's administrator password window must not reach the typing program while typing is on."""

    ENV_HELPER = ROOT / "system/nizho-polkit-agent-env"
    DROPIN = ROOT / "system/systemd/plasma-polkit-agent/50-nizho-typing.conf"

    def setUp(self):
        temp = tempfile.TemporaryDirectory(prefix="nizho-prompt-")
        self.addCleanup(temp.cleanup)
        self.home = Path(temp.name)
        self.run_dir = self.home / "run"
        self.run_dir.mkdir(mode=0o700)
        self.env = {"PATH": "/usr/bin:/bin", "HOME": str(self.home), "XDG_CONFIG_HOME": str(self.home),
                    "XDG_RUNTIME_DIR": str(self.run_dir), "XDG_CACHE_HOME": str(self.home / "cache"), "LANG": "C.UTF-8"}
        self.file = self.run_dir / "nizho-polkit-agent.env"

    def typing(self, choice):
        subprocess.run(["bash", str(HELPER), choice], check=True, capture_output=True, timeout=20, env=self.env)

    def prepare(self):
        return subprocess.run(["sh", str(self.ENV_HELPER)], capture_output=True, text=True, timeout=20, env=self.env)

    def test_with_typing_on_the_window_gets_no_typing_program(self):
        for choice in ("ta-sound", "ta-tamil99", "hi-sound", "hi-inscript"):
            with self.subTest(choice):
                self.typing(choice)
                self.assertEqual(self.prepare().returncode, 0)
                self.assertEqual(self.file.read_text(), "QT_IM_MODULE=compose\n")

    def test_with_typing_off_nothing_is_changed_and_an_old_file_goes(self):
        self.typing("ta-sound")
        self.prepare()
        self.typing("off")
        self.assertEqual(self.prepare().returncode, 0)
        self.assertFalse(self.file.exists())

    def test_the_on_screen_keyboard_keeps_working_in_the_window(self):
        subprocess.run(["kwriteconfig6", "--file", str(self.home / "kwinrc"), "--group", "Wayland", "--key", "InputMethod",
                        "/usr/share/applications/org.kde.plasma.keyboard.desktop"], check=True, env=self.env)
        self.assertEqual(self.prepare().returncode, 0)
        self.assertFalse(self.file.exists())

    def test_the_drop_in_runs_the_helper_first_and_never_stops_the_window(self):
        lines = [line for line in self.DROPIN.read_text().splitlines() if line and not line.startswith("#")]
        # The leading "-" makes systemd carry on when the helper fails or the file is missing.
        self.assertEqual(lines, ["[Service]", "ExecStartPre=-/usr/libexec/nizho-polkit-agent-env",
                                 "EnvironmentFile=-%t/nizho-polkit-agent.env"])
        build = (ROOT / "Containerfile").read_text()
        self.assertIn("COPY system/nizho-polkit-agent-env /usr/libexec/nizho-polkit-agent-env\n", build)
        self.assertIn("/usr/lib/systemd/user/plasma-polkit-agent.service.d/50-nizho-typing.conf\n", build)
        self.assertTrue(os.access(self.ENV_HELPER, os.X_OK))

    def text_input_requests(self):
        """What a QML password box asks the compositor's text input for, in a hidden desktop."""
        (self.home / "box.qml").write_text(BOX)
        (self.home / "bus.conf").write_text(BUS)
        subprocess.run(["dbus-run-session", f"--config-file={self.home / 'bus.conf'}", "--", "sh", "-c", HIDDEN, "hidden",
                        str(self.home), str(self.file)], env=self.env, capture_output=True, timeout=60)
        log = (self.home / "box.log").read_text(errors="replace")
        self.assertIn("wl_keyboard", log, "the box never got a keyboard, so this run proves nothing")
        return [line.split("-> ")[1] for line in log.splitlines() if "-> zwp_text_input_" in line]

    @unittest.skipUnless(all(shutil.which(tool) for tool in ("kwin_wayland", "qml6", "dbus-run-session")),
                         "needs kwin_wayland, qml6 and dbus-run-session")
    def test_the_password_box_stops_talking_to_the_typing_program(self):
        self.typing("off")
        self.prepare()
        self.assertTrue(any(".enable(" in request for request in self.text_input_requests()),
                        "without the change the box should use text input, or this test checks nothing")
        self.typing("ta-sound")
        self.prepare()
        self.assertEqual(self.text_input_requests(), [])


if __name__ == "__main__":
    unittest.main()
