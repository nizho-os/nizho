#!/usr/bin/env python3
"""The keyboard of the disk PIN: the same in the installer, at the start and in the setup.

    python3 -I scripts/test-keyboards.py

system/nizho-keyboards against made-up keymaps, and the two login scripts with a stand-in for cage. Nothing on this
computer is read or changed. With loadkeys, kbd's xkb/ keymaps and libxkbcommon at hand (in the Nizho image, not on
Ubuntu) the real French and German keyboards are compared too.
"""
import importlib.machinery
import importlib.util
import os
import shutil
import string
import subprocess
import tempfile
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
PROFILE = ROOT / "system/installer/live/live-profile"
SETUP = ROOT / "system/nizho-setup-profile"
HELPER = ROOT / "system/nizho-keyboard-env.sh"


def load():
    loader = importlib.machinery.SourceFileLoader("nizho_keyboards", str(ROOT / "system/nizho-keyboards"))
    module = importlib.util.module_from_spec(importlib.util.spec_from_loader(loader.name, loader))
    loader.exec_module(module)
    return module


import sys
sys.dont_write_bytecode = True
kb = load()
TABLE = "us\tus\t\tEnglish (US)\t<>\t\nfr\tfr\t\tFrench\t\"'^`\tshift\nde-nodeadkeys\tde\tnodeadkeys\tGerman (no dead keys)\t\t\n"


def layout(**changes):
    """A made-up keyboard: letters, digits, a dash and a space. `changes` are {"level_key": what it types}."""
    out = {(level, key): None for level in kb.LEVELS for key in kb.KEYS}
    keys = iter(k for k in kb.KEYS if k != 57)
    for sign in string.ascii_lowercase:
        key = next(keys)
        out[0, key], out[1, key] = sign, sign.upper()
    for sign in string.digits + "-":
        out[0, next(keys)] = sign
    out[0, 57] = " "
    out.update({tuple(int(n) for n in k[1:].split("_")): v for k, v in changes.items()})
    return out


class Compare(unittest.TestCase):
    def test_the_same_keys_are_offered_and_one_other_letter_is_not(self):
        self.assertEqual(kb.compare(layout(), layout()), ("", False))
        first = kb.KEYS[0]
        self.assertIsNone(kb.compare(layout(), layout(**{f"k0_{first}": "q"})))
        self.assertIsNone(kb.compare(layout(), layout(**{f"k0_{first}": None})))
        self.assertIsNone(kb.compare(layout(k0_57=None), layout()))     # no space

    def test_the_dash_of_the_recovery_key_must_agree_too(self):
        dash = next(key for (level, key), sign in layout().items() if sign == "-")
        self.assertIsNone(kb.compare(layout(), layout(**{f"k0_{dash}": "/"})))

    def test_a_sign_that_differs_on_any_key_is_named(self):
        spare = kb.KEYS[-1]
        self.assertEqual(kb.compare(layout(**{f"k0_{spare}": "<"}), layout(**{f"k0_{spare}": "|"})), ("<", False))
        # A letter with an accent is no sign the installer lets anyone use.
        self.assertEqual(kb.compare(layout(**{f"k0_{spare}": "é"}), layout()), ("", False))

    def test_what_a_dead_key_makes_is_named(self):
        spare = kb.KEYS[-1]
        same = {f"k0_{kb.KEYS[-2]}": "^"}
        self.assertEqual(kb.compare(layout(**{f"k0_{spare}": ("dead", "^")}, **same), layout(**same)), ("^", False))

    def test_digits_behind_shift_are_noticed(self):
        plain = layout()
        moved = {(1 if v and v in string.digits else level, key): v for (level, key), v in plain.items() if v}
        french = {**{k: None for k in plain}, **moved}
        self.assertEqual(kb.compare(french, french), ("", True))

    def test_the_kernel_table_is_read_as_the_kernel_uses_it(self):
        flags = bytes(1 if n in (0, 1) else 0 for n in range(256))
        plain = [0] * 128
        shift = [0] * 128
        plain[16], shift[16] = 0x0b61, 0x0b41                           # KT_LETTER a and A
        plain[3], shift[3] = 0x00e9 ^ 0xf000, 0x0032                    # U+00E9 and 2, as on a French keyboard
        plain[26] = 0x0502                                              # KT_DEAD
        data = b"bkeymap" + flags + b"".join(v.to_bytes(2, "little") for v in plain + shift)
        read = kb.parse_bkeymap(data)
        self.assertEqual([read[0, 16], read[1, 16], read[0, 3], read[1, 3], read[0, 26], read[2, 16]], ["a", "A", "é", "2", None, None])
        self.assertIsNone(kb.parse_bkeymap(b""))

    def test_names_and_variants(self):
        known = kb.names("! model\n  pc105  x: y\n\n! layout\n  fr              French\n  de  German\n\n! variant\n"
                         "  nodeadkeys      de: German (no dead keys)\n  oss  fr: French (alt.)\n\n! option\n  grp:x  de: no\n")
        self.assertEqual(known, {("fr", ""): "French", ("de", ""): "German", ("de", "nodeadkeys"): "German (no dead keys)",
                                 ("fr", "oss"): "French (alt.)"})
        self.assertEqual([kb.split_name(n, known) for n in ("fr", "de-nodeadkeys", "de-latin1", "xx")],
                         [("fr", ""), ("de", "nodeadkeys"), None, None])

    @unittest.skipUnless(shutil.which("loadkeys") and os.path.isdir(kb.KBD) and os.path.isfile(kb.RULES), "no kbd keymaps here")
    def test_the_real_french_and_german_keyboards_agree(self):
        known = kb.names(Path(kb.RULES).read_text(encoding="utf-8"))
        rows = {r[0]: r for r in kb.rows(("us", "fr", "de"), known, kb.console, kb.desktop_reader())}
        self.assertEqual({k: r[5] for k, r in rows.items()}, {"us": "", "fr": "shift", "de": ""})


class Start(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.dir = Path(tmp.name)
        (self.dir / "keyboards.tsv").write_text(TABLE, encoding="utf-8")
        (self.dir / "bin").mkdir()

    def sh(self, script, **env):
        base = {"PATH": f"{self.dir}/bin:/usr/bin:/bin", "NIZHO_KEYBOARDS": str(self.dir / "keyboards.tsv"), "DIR": str(self.dir)}
        return subprocess.run(["bash", "-c", script], env={**base, **env}, capture_output=True, text=True, timeout=20)

    def show(self, call):
        r = self.sh(f'. {HELPER}; {call}; echo "$?|${{XKB_DEFAULT_LAYOUT-none}}|${{XKB_DEFAULT_VARIANT-none}}|${{NIZHO_KEYBOARD-none}}"')
        self.assertEqual(r.stderr, "")
        return r.stdout.strip()

    def test_the_layout_that_belongs_to_a_keymap(self):
        self.assertEqual(self.show("nizho_keyboard fr"), "0|fr||fr")
        self.assertEqual(self.show("nizho_keyboard de-nodeadkeys"), "0|de|nodeadkeys|de-nodeadkeys")
        for unknown in ("de-latin1", "", "'f.'", "'$(touch x)'"):
            self.assertEqual(self.show(f"nizho_keyboard {unknown}"), "1|none|none|none", unknown)

    def test_the_installed_computer_knows_its_keyboard_from_the_kernel_command_line(self):
        for line, want in (("quiet rd.vconsole.keymap=us vconsole.keymap=fr rhgb\n", "0|fr||fr"),
                           ("vconsole.keymap=de-latin1", "1|none|none|none"), ("quiet", "1|none|none|none")):
            (self.dir / "cmdline").write_text(line)
            self.assertEqual(self.show(f"nizho_keyboard_of_start {self.dir}/cmdline"), want)

    def live(self, cage, profile=PROFILE):
        """Run a login script with a stand-in for cage. It stops when cage has nothing more to do."""
        (self.dir / "bin/cage").write_text("#!/bin/bash\n" + cage)
        (self.dir / "bin/tty").write_text("#!/bin/sh\necho /dev/tty1\n")
        (self.dir / "bin/sleep").write_text("#!/bin/sh\necho sleep >> $DIR/log\n")
        (self.dir / "bin/systemctl").write_text("#!/bin/sh\necho systemctl $* >> $DIR/log\n")
        for name in ("cage", "tty", "sleep", "systemctl"):
            (self.dir / "bin" / name).chmod(0o755)
        (self.dir / "bin/sudo").write_text("#!/bin/sh\nprintf '%s\\n' \"$*\" >> $DIR/log\n")
        (self.dir / "bin/sudo").chmod(0o755)
        self.sh(profile.read_text().replace("/usr/share/nizho/keyboard-env.sh", str(HELPER)).replace("/var/lib/", f"{self.dir}/"),
                HOME=str(self.dir), XDG_RUNTIME_DIR=str(self.dir))
        return (self.dir / "log").read_text().splitlines()

    def test_the_installer_comes_back_with_the_chosen_keyboard(self):
        log = self.live('''echo "run ${XKB_DEFAULT_LAYOUT-none} ${NIZHO_KEYBOARD-none}" >> $DIR/log
n=$(grep -c run $DIR/log)
[ $n = 1 ] && { printf fr > "$NIZHO_INSTALL_KEYBOARD_FILE"; exit 0; }
rm -f "$NIZHO_INSTALL_KEYBOARD_FILE"
[ $n -lt 3 ] && exit 0
exit 1
''')
        self.assertEqual(log[:5], ["run none none", "run fr fr", "sleep", "run fr fr", "sleep"])

    def test_the_window_always_comes_back_once_an_install_has_begun(self):
        # Four crashes while an install has said something, then, without it, three starts that fail.
        (self.dir / "live").write_text(PROFILE.read_text().replace("/run/nizho-install/events", f"{self.dir}/events"))
        log = self.live('''echo run >> $DIR/log
if [ $(grep -c run $DIR/log) -le 4 ]; then touch $DIR/events; else rm -f $DIR/events; fi
exit 1
''', self.dir / "live")
        self.assertEqual(log.count("run"), 7)

    def test_the_setup_starts_with_the_keyboard_of_the_installer(self):
        self.assertIn("system/nizho-setup-profile /home/nizhosetup/.bash_profile", (ROOT / "Containerfile").read_text())
        text = SETUP.read_text()
        self.assertLess(text.index("nizho_keyboard_of_start"), text.index("cage -- /usr/bin/nizho-oobe"))

    def test_the_setup_comes_back_with_another_keyboard_and_ends_otherwise(self):
        log = self.live('''echo "run ${XKB_DEFAULT_LAYOUT-none}" >> $DIR/log
[ $(grep -c run $DIR/log) = 1 ] && printf 'fr\nlayout=fr\n' > "$NIZHO_SETUP_KEYBOARD_FILE"
exit 0
''', SETUP)
        self.assertEqual(log, ["run none", "run fr"])
        (self.dir / "log").unlink()
        # One that can't be set: the setup comes back and says so. One that dies: the text setup.
        log = self.live('''echo "run ${XKB_DEFAULT_LAYOUT-none}" >> $DIR/log
[ $(grep -c run $DIR/log) = 1 ] && printf 'xx\n' > "$NIZHO_SETUP_KEYBOARD_FILE" && exit 0
exit 1
''', SETUP)
        self.assertEqual(log, ["run none", "run none", "-n /usr/libexec/nizho-firstboot"])
        # One that dies when the account is ready: the computer restarts, instead of a command line that nobody asked for.
        (self.dir / "log").unlink()
        log = self.live("touch $DIR/nizho-firstboot-done\nexit 1\n", SETUP)
        self.assertEqual(log, ["-n /usr/libexec/nizho-firstboot", "systemctl reboot"])
        (self.dir / "nizho-firstboot-done").unlink()

    def test_the_text_setup_gives_the_sign_in_the_keyboard_the_password_was_typed_with(self):
        text = (ROOT / "system/nizho-firstboot").read_text()
        start = text.index("# The keyboard of this console")
        (self.dir / "cmdline").write_text("quiet vconsole.keymap=fr")
        call = text[start:text.index("if ! spin", start)].replace("/usr/share/nizho/keyboard-env.sh", str(HELPER))
        call = call.replace("nizho_keyboard_of_start", f"nizho_keyboard_of_start {self.dir}/cmdline").replace("/usr/libexec/nizho-oobe-apply", "helper")
        (self.dir / "cmdline2").write_text("quiet vconsole.keymap=de-nodeadkeys")
        r = self.sh(f'helper() {{ cat; echo "$#|${{11}}"; }}; username=ann autologin=0 password=pw; {call.replace("/cmdline", "/cmdline2")}\nconfigure_account')
        self.assertEqual(r.stdout, "pw\n11|de(nodeadkeys)\n", r.stderr)
        r = self.sh(f'helper() {{ cat; echo "$#|${{11}}"; }}; username=ann autologin=0 password=pw; {call}\nconfigure_account')
        self.assertEqual(r.stdout, "pw\n11|fr\n", r.stderr)


class Image(unittest.TestCase):
    def test_the_image_makes_the_list_and_checks_the_start(self):
        text = (ROOT / "Containerfile").read_text()
        self.assertIn("/usr/libexec/nizho-keyboards > /usr/share/nizho/keyboards.tsv", text)
        self.assertIn("COPY system/nizho-keyboard-env.sh /usr/share/nizho/keyboard-env.sh", text)
        # A list that cannot be made does not stop an update: half a list must not stay either.
        step = text[text.index("RUN python3 -I /usr/libexec/nizho-keyboards"):].split("\nCOPY")[0].split("\n#")[0]
        with tempfile.TemporaryDirectory() as d:
            for result, there in ((0, True), (1, False)):
                run = step.removeprefix("RUN ").replace("python3 -I /usr/libexec/nizho-keyboards", f"sh -c 'echo us; exit {result}'")
                run = run.replace("/usr/share/nizho", d)
                self.assertEqual(subprocess.run(["sh", "-ec", run], capture_output=True).returncode, 0)
                self.assertEqual((Path(d) / "keyboards.tsv").exists(), there)
        # Without a console keymap in the first part of the start, every PIN is read as on a US keyboard. A vconsole.conf
        # with an XKB layout there would win over the one on the kernel command line (plymouth, parse_vconsole_conf).
        after = text[text.index("dracut --force --no-hostonly"):]
        self.assertIn("test-start-keyboard", after[:900])


if __name__ == "__main__":
    unittest.main()
