#!/usr/bin/env python3
"""Run nvidia/kmod-sign.sh and nvidia/verify-module.sh on stand-in modules with a throwaway key.

    python3 -I scripts/test-nvidia-module-signing.py

A stand-in module is a small ELF file with a .modinfo section, which is what modinfo reads. The
signing is done by the kernel's real sign-file from this computer's kernel headers; without it
(or gcc, objcopy, modinfo, openssl) the tests are skipped. Every key is made in a temporary
folder and deleted with it. Nothing is loaded into any kernel.
"""
import glob
import os
import shutil
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
NVIDIA = ROOT / "nvidia"
CN = "Nizho kernel module signing key"
TEST_CN = "Nizho TEST kernel module signing key"
KVER = "7.3.10-200.fc44.x86_64"
SIGN_FILES = sorted(glob.glob("/usr/lib/modules/*/build/scripts/sign-file") +
                    glob.glob("/usr/src/linux-headers-*/scripts/sign-file") +
                    glob.glob("/usr/src/kernels/*/scripts/sign-file"))
TOOLS = all(shutil.which(t) for t in ("gcc", "objcopy", "modinfo", "openssl", "xz", "zstd"))


@unittest.skipUnless(SIGN_FILES and TOOLS, "needs the kernel's sign-file, gcc, objcopy, modinfo, openssl, xz, zstd")
class SigningTest(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.tmp = tempfile.TemporaryDirectory(prefix="nizho-kmod-test-")
        cls.dir = Path(cls.tmp.name)
        cls.key, cls.cert = cls.make_key("good")
        cls.other_key, cls.other_cert = cls.make_key("other")  # same name, different key
        cls.test_key, cls.test_cert = cls.make_key("test", cn=TEST_CN)
        subprocess.run(["gcc", "-c", "-x", "c", "-o", str(cls.dir / "empty.o"), "-"], input="", text=True, check=True)

    @classmethod
    def tearDownClass(cls):
        cls.tmp.cleanup()

    @classmethod
    def make_key(cls, name, cn=CN):
        key, cert = cls.dir / f"{name}.priv", cls.dir / f"{name}.der"
        subprocess.run(["openssl", "req", "-new", "-x509", "-newkey", "rsa:2048", "-nodes", "-sha256", "-days", "1",
                        "-subj", f"/CN={cn}/", "-addext", "basicConstraints=critical,CA:FALSE",
                        "-addext", "extendedKeyUsage=codeSigning,1.3.6.1.4.1.2312.16.1.2",
                        "-keyout", str(key), "-outform", "DER", "-out", str(cert)], check=True, capture_output=True)
        return key, cert

    def setUp(self):
        self.work = Path(tempfile.mkdtemp(dir=self.dir))
        self.stage, self.out = self.work / "stage", self.work / "signed"

    def module(self, name, suffix=".ko.xz", licence="Dual MIT/GPL", kver=KVER, where="lib/modules",
               folder="extra/nvidia"):
        info = self.work / "modinfo"
        info.write_bytes(f"license={licence}\0vermagic={kver} SMP preempt\0name={name}\0".encode())
        folder = self.stage / where / KVER / folder
        folder.mkdir(parents=True, exist_ok=True)
        plain = folder / f"{name}.ko"
        subprocess.run(["objcopy", "--add-section", f".modinfo={info}", str(self.dir / "empty.o"), str(plain)],
                       check=True)
        if suffix == ".ko.xz":
            subprocess.run(["xz", "-f", str(plain)], check=True)
        elif suffix == ".ko.zst":
            subprocess.run(["zstd", "-q", "-f", "--rm", str(plain)], check=True)
        return folder / f"{name}{suffix}"

    def sign(self, key=None, cert=None, kind="release"):
        env = {"PATH": os.environ["PATH"], "NIZHO_KMOD_KVER": KVER, "NIZHO_KMOD_STAGE": str(self.stage),
               "NIZHO_KMOD_KIND": kind,
               "NIZHO_KMOD_OUT": str(self.out), "NIZHO_KMOD_KEY": str(key or self.key),
               "NIZHO_KMOD_CERT": str(cert or self.cert), "NIZHO_KMOD_SIGN_FILE": SIGN_FILES[-1]}
        return subprocess.run(["bash", str(NVIDIA / "kmod-sign.sh")], env=env, capture_output=True, text=True)

    def check(self, path, cert=None, kver=KVER):
        script = '. "$1"; check_module "$2" "$3" "$4"'
        return subprocess.run(["bash", "-c", script, "bash", str(NVIDIA / "verify-module.sh"), str(path),
                               str(cert or self.cert), kver], capture_output=True, text=True)

    def shipped(self, name):
        return self.out / KVER / "extra" / "nvidia" / name

    def test_modules_are_signed_and_keep_their_paths(self):
        self.module("nvidia")
        self.module("nvidia-drm", suffix=".ko.zst", where="usr/lib/modules")
        self.module("nvidia-peermem", suffix=".ko", licence="Dual BSD/GPL")
        result = self.sign()
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertIn("signed and checked 3 module file(s)", result.stdout)
        for name in ("nvidia.ko.xz", "nvidia-drm.ko.zst", "nvidia-peermem.ko"):
            self.assertEqual(self.check(self.shipped(name)).returncode, 0, name)
        self.assertEqual(sorted(p.name for p in self.shipped("nvidia.ko.xz").parent.iterdir()),
                         ["nvidia-drm.ko.zst", "nvidia-peermem.ko", "nvidia.ko.xz"])

    def test_xz_modules_use_the_check_the_kernel_can_read(self):
        self.module("nvidia")
        self.assertEqual(self.sign().returncode, 0)
        listing = subprocess.run(["xz", "--robot", "--list", "-v", str(self.shipped("nvidia.ko.xz"))],
                                 capture_output=True, text=True, check=True).stdout
        self.assertIn("CRC32", listing)
        self.assertNotIn("CRC64", listing)

    def test_an_already_signed_module_ends_with_one_signature(self):
        plain = self.module("nvidia", suffix=".ko")
        subprocess.run([SIGN_FILES[-1], "sha256", str(self.other_key), str(self.other_cert), str(plain)], check=True)
        self.assertEqual(self.sign().returncode, 0)
        data = self.shipped("nvidia.ko").read_bytes()
        self.assertEqual(data.count(b"~Module signature appended~\n"), 1)

    def test_a_key_that_does_not_belong_to_the_certificate_is_refused(self):
        self.module("nvidia")
        result = self.sign(key=self.other_key)
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("does not belong", result.stderr)
        self.assertFalse(self.out.exists())

    def test_a_signature_from_another_key_with_the_same_name_does_not_pass(self):
        self.module("nvidia")
        self.assertEqual(self.sign().returncode, 0)
        result = self.check(self.shipped("nvidia.ko.xz"), cert=self.other_cert)
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("is not signed with the key", result.stderr)

    def test_a_changed_module_does_not_pass(self):
        self.module("nvidia", suffix=".ko")
        self.assertEqual(self.sign().returncode, 0)
        path = self.shipped("nvidia.ko")
        data = bytearray(path.read_bytes())
        data[20] ^= 1
        path.write_bytes(bytes(data))
        self.assertNotEqual(self.check(path).returncode, 0)

    def test_an_unsigned_module_does_not_pass(self):
        self.assertNotEqual(self.check(self.module("nvidia")).returncode, 0)

    def test_wrong_licence_and_wrong_kernel_stop_the_build(self):
        for extra, words in (({"licence": "NVIDIA"}, "has licence"), ({"kver": "7.0.0"}, "was built for")):
            shutil.rmtree(self.stage, ignore_errors=True)
            self.module("nvidia", **extra)
            result = self.sign()
            self.assertNotEqual(result.returncode, 0, words)
            self.assertIn(words, result.stderr)

    def test_no_module_at_all_stops_the_build(self):
        self.stage.mkdir()
        result = self.sign()
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("nothing was signed", result.stderr)

    def test_missing_secret_and_missing_certificate_say_what_to_do(self):
        self.module("nvidia")
        result = self.sign(key=self.work / "none")
        self.assertIn("build secret 'modsign' is missing", result.stderr)
        result = self.sign(cert=self.work / "none")
        self.assertIn("keys/nizho-kmod.der is missing", result.stderr)
        self.assertNotEqual(result.returncode, 0)

    def test_a_certificate_with_another_name_is_refused(self):
        key, cert = self.make_key("named", cn="ArkaOS kernel module signing key")
        self.module("nvidia")
        result = self.sign(key=key, cert=cert)
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("needs the certificate CN=" + CN, result.stderr)

    def test_a_release_build_never_signs_with_the_test_key_and_a_test_build_never_with_the_real_one(self):
        self.module("nvidia")
        for kind, key, cert, words in (
                ("release", self.test_key, self.test_cert, "a release build needs the certificate CN=" + CN),
                ("test", self.key, self.cert, "a test build needs the certificate CN=" + TEST_CN),
                # the right certificate, but the other key behind it
                ("release", self.test_key, self.cert, "a release build takes only the release key"),
                ("test", self.key, self.test_cert, "a test build takes only the test key")):
            result = self.sign(key=key, cert=cert, kind=kind)
            self.assertNotEqual(result.returncode, 0, words)
            self.assertIn(words, result.stderr)
            self.assertFalse(self.out.exists(), "nothing was signed")
        result = self.sign(key=self.test_key, cert=self.test_cert, kind="test")
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertIn("with the test key", result.stdout)
        # The shipped module passes against the test certificate only.
        self.assertEqual(self.check(self.shipped("nvidia.ko.xz"), cert=self.test_cert).returncode, 0)
        self.assertNotEqual(self.check(self.shipped("nvidia.ko.xz"), cert=self.cert).returncode, 0)
        self.assertNotEqual(self.sign(kind="").returncode, 0, "the kind of key must be named")

    def test_only_the_five_nvidia_modules_under_extra_are_signed(self):
        cases = (dict(name="evil"),                                   # another name, right folder
                 dict(name="nvidia-extra"),
                 dict(name="nvidia", folder="kernel/drivers/video"),  # right name, not under extra/
                 dict(name="nvidia", folder="updates"),
                 dict(name="nvidia-drm", folder="extra/a/b"),          # too deep
                 dict(name="nvidia", kver="7.0.0", folder="../7.0.0/extra"))   # another kernel's folder
        for case in cases:
            shutil.rmtree(self.stage, ignore_errors=True)
            self.module("nvidia")
            self.module("nvidia-uvm")
            self.module(**case)
            result = self.sign()
            self.assertNotEqual(result.returncode, 0, case)
            self.assertIn("unexpected module file", result.stderr)
            self.assertFalse(self.out.exists(), f"nothing at all is signed: {case}")
        # The same module twice, and a compression the script does not know, stop it too.
        shutil.rmtree(self.stage, ignore_errors=True)
        self.module("nvidia")
        self.module("nvidia", folder="extra")
        self.assertIn("is there twice", self.sign().stderr)
        self.assertFalse(self.out.exists())
        shutil.rmtree(self.stage, ignore_errors=True)
        plain = self.module("nvidia", suffix=".ko")
        plain.rename(plain.with_name("nvidia.ko.gz"))
        self.assertIn("unexpected module file", self.sign().stderr)
        # All five names pass, in extra/ or one folder below it.
        shutil.rmtree(self.stage, ignore_errors=True)
        for name in ("nvidia", "nvidia-modeset", "nvidia-drm", "nvidia-uvm"):
            self.module(name)
        self.module("nvidia-peermem", licence="Dual BSD/GPL", folder="extra")
        result = self.sign()
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertIn("signed and checked 5 module file(s)", result.stdout)


if __name__ == "__main__":
    sys.exit(unittest.main(verbosity=1))
