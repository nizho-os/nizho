#!/usr/bin/env python3
"""Test system/nizho-sign-in and the start choice of the text setup, offline and unprivileged.

    python3 -I scripts/test-sign-in.py

SDDM's files, /sys, /proc and the LUKS header are stand-ins in a temporary folder. Nothing on this computer is changed.
"""
import json
import os
import pwd
import re
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path
from xml.etree import ElementTree as ET

ROOT = Path(__file__).resolve().parent.parent
SCRIPT = ROOT / "system" / "nizho-sign-in"
ME = pwd.getpwuid(os.getuid())
TPM_PIN = {"type": "systemd-tpm2", "keyslots": ["2"], "tpm2-pin": True}
TPM_ONLY = {"type": "systemd-tpm2", "keyslots": ["2"]}
RECOVERY = {"type": "systemd-recovery", "keyslots": ["1"]}
UUID = "11111111-2222-3333-4444-555555555555"
TPM_ARGS = f"rw rd.luks.uuid=luks-{UUID} rd.luks.options=tpm2-device=auto"


class Case(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory(prefix="nizho-sign-in-test-")
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name)

    def put(self, path, text):
        file = self.root / path.lstrip("/")
        file.parent.mkdir(parents=True, exist_ok=True)
        file.write_text(text)
        return file

    def run_helper(self, *args, uid=str(ME.pw_uid), **extra):
        env = {"PATH": "/usr/bin:/bin", "NIZHO_SIGN_IN_TEST": "1", "NIZHO_SIGN_IN_ROOT": str(self.root),
               "NIZHO_SIGN_IN_CRYPTSETUP": str(self.root / "cryptsetup"), **extra}
        if uid is not None:
            env["PKEXEC_UID"] = uid
        return subprocess.run([sys.executable, "-I", str(SCRIPT), *args], env=env, capture_output=True, text=True,
                              stdin=subprocess.DEVNULL)


@unittest.skipUnless(1000 <= ME.pw_uid < 60000, "needs an ordinary account")
class SignInTest(Case):
    OURS = "etc/sddm.conf.d/20-autologin.conf"

    def status(self):
        result = self.run_helper("status")
        self.assertEqual(result.returncode, 0, result.stderr)
        return result.stdout.strip()

    def test_the_account_that_asked_is_signed_in_once_per_start(self):
        self.assertEqual(self.status(), "")
        result = self.run_helper("auto")
        self.assertEqual(result.returncode, 0, result.stderr)
        file = self.root / self.OURS
        self.assertEqual(file.read_text(), f"[Autologin]\nUser={ME.pw_name}\nSession=plasma.desktop\nRelogin=false\n")
        self.assertEqual(file.stat().st_mode & 0o777, 0o644)
        self.assertEqual(os.listdir(file.parent), [file.name], "no temporary file may stay")
        self.assertEqual(self.status(), ME.pw_name)

    def test_setup_writes_the_same_file(self):
        self.run_helper("auto")
        line = re.search(r"printf '(\[Autologin\][^']*)'", (ROOT / "system" / "nizho-oobe-apply").read_text()).group(1)
        self.assertEqual(line.replace("\\n", "\n").replace("%s", ME.pw_name), (self.root / self.OURS).read_text())

    def test_asking_for_the_password_signs_nobody_in(self):
        self.run_helper("auto")
        self.assertEqual(self.run_helper("ask", uid=None).returncode, 0)
        self.assertEqual(self.status(), "")
        self.assertFalse((self.root / self.OURS).exists())
        self.assertEqual(self.run_helper("ask").returncode, 0, "asking twice is fine")

    def test_what_plasmas_page_wrote_does_not_win(self):
        theirs = self.put("/etc/sddm.conf.d/kde_settings.conf",
                          "[Autologin]\nRelogin=true\nSession=plasma\nUser=mala\n\n[Theme]\nCurrent=nizho\n[Users]\nMaximumUid=60000\n")
        self.put("/etc/sddm.conf", "[Autologin]\n# User=x\nUser = kavi # note\n[General]\nNumlock=on\n")
        self.assertEqual(self.status(), "kavi", "the last file wins, as in SDDM")
        self.assertEqual(self.run_helper("auto").returncode, 0)
        self.assertEqual(self.status(), ME.pw_name)
        self.assertEqual(theirs.read_text(), "[Autologin]\n\n[Theme]\nCurrent=nizho\n[Users]\nMaximumUid=60000\n")
        self.assertEqual((self.root / "etc/sddm.conf").read_text(), "[Autologin]\n# User=x\n[General]\nNumlock=on\n")
        theirs.write_text("[Autologin]\nUser=mala\n")
        self.assertEqual(self.run_helper("ask").returncode, 0)
        self.assertEqual(self.status(), "")

    def test_a_user_key_in_another_section_or_a_hidden_file_is_not_autologin(self):
        self.put("/etc/sddm.conf.d/50-x.conf", "[Users]\nUser=mala\n")
        self.put("/etc/sddm.conf.d/.old.conf", "[Autologin]\nUser=mala\n")
        self.assertEqual(self.status(), "")

    def test_a_setting_that_cannot_be_changed_is_reported(self):
        self.put("/usr/lib/sddm/sddm.conf.d/x.conf", "[Autologin]\nUser=mala\n")
        result = self.run_helper("ask")
        self.assertEqual(result.returncode, 1)
        self.assertIn("another SDDM setting", result.stderr)

    def test_unreadable_settings_are_not_reported_as_off(self):
        self.put("/etc/sddm.conf.d/kde_settings.conf", "[Autologin]\nUser=mala\n").chmod(0)
        self.assertEqual(self.run_helper("status").returncode, 1)

    def test_only_a_persons_account_that_came_through_pkexec(self):
        for uid in (None, "", "0", "65534", "59999", "-1", "abc", f"{ME.pw_uid} ", f"{ME.pw_uid}\n", "1" * 12):
            self.assertEqual(self.run_helper("auto", uid=uid).returncode, 1, uid)
        self.assertFalse((self.root / self.OURS).exists())

    def test_fixed_words_only(self):
        for args in ([], ["on"], ["auto", "mala"], ["ask", "x"], ["--help"], ["auto\n"], ["", "auto"]):
            self.assertEqual(self.run_helper(*args).returncode, 2, args)
        self.assertFalse((self.root / "etc").exists())

    def test_without_root_or_the_test_switch_nothing_is_changed(self):
        for word in ("auto", "ask", "disk"):
            self.assertEqual(self.run_helper(word, NIZHO_SIGN_IN_TEST="0").returncode, 77)


class DiskTest(Case):
    def device(self, name, number, below=(), uuid=None):
        block = self.root / "sys/class/block" / name
        block.mkdir(parents=True)
        if uuid:
            self.put(f"/sys/class/block/{name}/dm/uuid", uuid + "\n")
            self.put(f"/sys/class/block/{name}/dm/name", f"luks-{UUID}\n")
        for part in below:
            (block / "slaves" / part).mkdir(parents=True)
        numbers = self.root / "sys/dev/block"
        numbers.mkdir(parents=True, exist_ok=True)
        (numbers / number).symlink_to(block)

    def system(self, *tokens, cmdline="rw quiet", uuid="CRYPT-LUKS2-abc-luks"):
        """An installed Nizho: composefs on /, the disk on /sysroot, LUKS below it."""
        self.put("/proc/self/mountinfo", "22 1 0:35 / / ro - overlay composefs ro\n30 22 253:0 / /sysroot rw - xfs /dev/mapper/r rw\n")
        self.put("/proc/cmdline", cmdline + "\n")
        self.device("nvme0n1p3", "259:3")
        self.device("dm-0", "253:0", ["nvme0n1p3"], uuid)
        self.header(*tokens)

    def header(self, *tokens):
        dump = json.dumps({"keyslots": {}, "tokens": {str(i): t for i, t in enumerate(tokens)}})
        self.put("/cryptsetup", f"#!/bin/sh\n[ \"$*\" = 'luksDump --dump-json-metadata /dev/nvme0n1p3' ] || exit 1\n"
                                f"cat <<'X'\n{dump}\nX\n").chmod(0o755)

    def word(self):
        self.assertEqual(self.run_helper("disk").returncode, 0)
        file = self.root / "run/nizho/disk-unlock"
        self.assertEqual(file.stat().st_mode & 0o777, 0o644)
        return file.read_text()

    def test_the_installers_chip_and_pin(self):
        self.system(RECOVERY, TPM_PIN, cmdline=TPM_ARGS)
        self.assertEqual(self.word(), "pin\n")

    def test_a_passphrase(self):
        self.system(RECOVERY)
        self.assertEqual(self.word(), "passphrase\n")

    def test_luks_1_does_not_say_whether_something_is_typed(self):
        """clevis can open it by itself, and nothing in the header shows that."""
        self.system(uuid="CRYPT-LUKS1-abc-luks")
        self.assertEqual(self.word(), "unknown\n")

    def test_a_secret_that_is_handed_over_is_not_typed(self):
        changes = [(path, "x") for path in (f"/etc/cryptsetup-keys.d/luks-{UUID}.key", f"/run/cryptsetup-keys.d/luks-{UUID}.key",
                                            "/run/credentials/@system/cryptsetup.passphrase",
                                            "/run/credentials/@encrypted/cryptsetup.tpm2-pin")]
        changes += [("/proc/cmdline", f"{TPM_ARGS} {word}\n") for word in (
            "systemd.set_credential=cryptsetup.tpm2-pin:1234", "systemd.set_credential_binary=cryptsetup.passphrase:eA==",
            'systemd.set_credential="cryptsetup.passphrase:a b"')]
        for tokens in ([RECOVERY, TPM_PIN], [RECOVERY]):
            for path, text in changes:
                with self.subTest(path=path, text=text), tempfile.TemporaryDirectory() as folder:
                    self.root = Path(folder)
                    self.system(*tokens, cmdline=TPM_ARGS)
                    self.put(path, text)
                    self.assertEqual(self.word(), "unknown\n")

    def test_other_keys_and_credentials_do_not_matter(self):
        self.system(RECOVERY, TPM_PIN, cmdline=f"{TPM_ARGS} systemd.set_credential=firstboot.locale:C")
        self.put("/etc/cryptsetup-keys.d/data.key", "x")
        self.put("/run/credentials/@system/firstboot.locale", "C")
        self.assertEqual(self.word(), "pin\n")

    def test_a_chip_without_a_pin_is_never_called_a_pin(self):
        for tokens in ([TPM_ONLY], [TPM_PIN, TPM_ONLY], [{**TPM_ONLY, "tpm2-pin": False}], [{**TPM_ONLY, "tpm2-pin": "yes"}]):
            for args in (TPM_ARGS, "rw"):
                with self.subTest(tokens=tokens, args=args), tempfile.TemporaryDirectory() as folder:
                    self.root = Path(folder)
                    self.system(*tokens, cmdline=args)
                    self.assertEqual(self.word(), "chip\n")

    def test_no_encryption(self):
        self.put("/proc/self/mountinfo", "30 22 259:3 / /sysroot rw - xfs /dev/nvme0n1p3 rw\n")
        self.put("/proc/cmdline", "rw\n")
        self.device("nvme0n1p3", "259:3")
        self.assertEqual(self.word(), "none\n")

    def test_every_disk_below_a_volume_counts(self):
        self.system(RECOVERY)
        self.device("dm-1", "253:1", ["dm-0"], "LVM-abc")
        self.put("/proc/self/mountinfo", "30 22 253:1 / /sysroot rw - xfs /dev/mapper/v rw\n")
        self.assertEqual(self.word(), "passphrase\n")
        self.device("sda1", "8:1")
        (self.root / "sys/class/block/dm-1/slaves/sda1").mkdir()
        self.assertEqual(self.word(), "none\n")

    def test_anything_unclear_is_unknown(self):
        for change in (
            lambda: self.header(TPM_PIN),                                            # no tpm2-device option: not sure what is asked
            lambda: self.header({"type": "clevis", "keyslots": ["1"]}),
            lambda: self.header({"type": "systemd-fido2", "keyslots": ["1"]}),
            lambda: self.put("/proc/cmdline", "rd.luks.key=/keyfile\n"),
            lambda: self.put("/proc/cmdline", f"rd.luks.options={UUID}=try-empty-password\n"),
            lambda: self.put("/etc/crypttab", f"luks-{UUID} UUID={UUID} /root/key luks\n"),
            lambda: self.put("/etc/crypttab", f"luks-{UUID} UUID={UUID} none fido2-device=auto\n"),
            lambda: self.put("/cryptsetup", "#!/bin/sh\nexit 1\n").chmod(0o755),
            lambda: self.put("/cryptsetup", "#!/bin/sh\necho '{}'\n").chmod(0o755),
            lambda: self.put("/sys/class/block/dm-0/dm/uuid", "CRYPT-PLAIN-x\n"),
            lambda: self.put("/proc/self/mountinfo", "22 1 0:35 / / rw - btrfs /dev/x rw\n"),
            lambda: (self.root / "proc/self/mountinfo").unlink(),
        ):
            with tempfile.TemporaryDirectory() as folder:
                self.root = Path(folder)
                self.system(RECOVERY)
                change()
                self.assertEqual(self.word(), "unknown\n")

    def test_another_volumes_key_file_does_not_matter(self):
        self.system(RECOVERY)
        self.put("/etc/crypttab", f"swap /dev/sda2 /dev/urandom swap\nluks-{UUID} UUID={UUID} none discard\n")
        self.assertEqual(self.word(), "passphrase\n")


class ImageTest(unittest.TestCase):
    def test_the_policy_always_asks_for_an_administrators_password(self):
        (action,) = ET.parse(ROOT / "system/polkit/org.nizho.sign-in.policy").getroot().iter("action")
        self.assertEqual({d.tag: d.text for d in action.find("defaults")},
                         {"allow_any": "auth_admin", "allow_inactive": "auth_admin", "allow_active": "auth_admin"})
        self.assertEqual([a.text for a in action.iter("annotate")], ["/usr/libexec/nizho-sign-in"])

    def test_the_image_installs_and_starts_it_before_setup(self):
        text = (ROOT / "Containerfile").read_text()
        for source, target in (("system/nizho-sign-in", "/usr/libexec/nizho-sign-in"),
                               ("system/polkit/org.nizho.sign-in.policy", "/usr/share/polkit-1/actions/org.nizho.sign-in.policy"),
                               ("system/systemd/nizho-disk-unlock.service", "/usr/lib/systemd/system/nizho-disk-unlock.service")):
            self.assertIn(f"COPY {source} {target}\n", text)
        self.assertRegex(text, r"systemctl enable [^\n]*nizho-disk-unlock\.service")
        unit = (ROOT / "system/systemd/nizho-disk-unlock.service").read_text()
        self.assertIn("ExecStart=/usr/libexec/nizho-sign-in disk\n", unit)
        self.assertIn("Before=getty@tty1.service\n", unit)


    def test_a_locked_screen_asks_for_the_password_at_once(self):
        """Plasma's default (LockGrace=5) opens a screen that locked by itself without one for 5 seconds."""
        text = (ROOT / "Containerfile").read_text()
        self.assertIn(r"printf '\n[Daemon]\nLockGrace=0\n' >> /etc/xdg/kscreenlockerrc", text)
        self.assertNotRegex(text, r"LockOnResume=false|RequirePassword=false|\nLock=false")


class TextSetupTest(unittest.TestCase):
    """The fallback setup in the console follows the graphical one."""

    def choices(self, word):
        text = (ROOT / "system" / "nizho-firstboot").read_text()
        function = re.search(r"^start_choices\(\) \{.*?^\}$", text, re.M | re.S).group(0)
        names = ("first_auto", "first_title", "first_text", "second_title", "second_text", "start_note")
        out = subprocess.run(["bash", "-c", function + '\nstart_choices "$1"\nprintf "%s\\n" ' + " ".join(f'"${n}"' for n in names),
                              "x", word], capture_output=True, text=True, check=True).stdout
        return dict(zip(names, out.split("\n")))

    def test_only_a_typed_disk_secret_makes_signing_in_the_first_choice(self):
        for word in ("pin", "passphrase"):
            self.assertEqual(self.choices(word)["first_auto"], "1", word)
        for word in ("", "none", "chip", "unknown", "PIN"):
            got = self.choices(word)
            self.assertEqual((got["first_auto"], got["first_title"]), ("0", "Ask for my password"), word)

    def test_the_words_are_those_of_the_graphical_setup(self):
        rust = (ROOT / "nizho-shell/nizho-shell-common/src/disk_unlock.rs").read_text().split("#[cfg(test)]")[0]
        for word in ("pin", "passphrase", "none"):
            for name, text in self.choices(word).items():
                if name != "first_auto" and text:
                    self.assertIn(f'"{text}"', rust, (word, name))

    def test_enter_takes_the_first_choice_and_every_line_fits(self):
        text = (ROOT / "system" / "nizho-firstboot").read_text()
        self.assertIn('start_choice="${start_choice:-1}"', text)
        self.assertIn('if [[ "$start_choice" = 1 ]]; then autologin=$first_auto; else autologin=$(( 1 - first_auto )); fi', text)
        draw = re.search(r"^pad\(\) \{.*?(?=^draw_panel)", text, re.M | re.S).group(0)
        step = re.search(r"^start_choices\(\) \{.*?(?=^start_choice=$)", text, re.M | re.S).group(0)
        for word in ("pin", "passphrase", "none"):
            shown = step.replace("$(cat /run/nizho/disk-unlock 2>/dev/null || true)", word)
            self.assertNotEqual(shown, step)
            out = subprocess.run(["bash", "-c", "COLS=80 LW=18 RW=59 B= C= BL= G= Y= D= E=\n" + draw + shown],
                                 capture_output=True, text=True, check=True).stdout.splitlines()
            self.assertTrue(all(len(re.sub(r"\x1b\[[0-9;]*[JH]", "", line)) == 80 for line in out), out)
            last = self.choices(word)["start_note"] or self.choices(word)["second_text"]
            self.assertIn(last.split()[-1], "\n".join(out), "the last line must not be cut off")


if __name__ == "__main__":
    unittest.main()
