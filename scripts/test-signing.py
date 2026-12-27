#!/usr/bin/env python3
"""Check how Nizho images are signed and how installed systems verify them, offline.

    python3 -I scripts/test-signing.py

Two kinds of test. The setup tests read the repository (workflows, Containerfile, the policy files and
cosign.pub) and check that they agree with each other, so a build can never go green while quietly skipping
its signing step. The round-trip tests use a throwaway key and the real cosign program, if it is installed,
to show that a signature checks out, and that a wrong key or a changed file does not.
"""
import hashlib
import os
import re
import shutil
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
WORKFLOWS = ROOT / ".github" / "workflows"

# SHA-256 of the DER form of public keys that must never sign Nizho images again. The first one is the
# key ArkaOS used before the project was renamed.
RETIRED_KEYS = {
    "2c1f5ca087a4e9755500ee0f88ce6efa401dbff0600d5c53258194996383b0cd": "ArkaOS signing key",
    # ArkaOS's kernel-module certificate (keys/arka-kmod.der): the file and its public key.
    "5298adc427cdc01668ecbf899e02f03701807e634fe0302c86c43bb85809049c": "ArkaOS module certificate",
    "129d15379f9aca0569e0b78a7a5779a818da81bcf872802a19b5cea764fd4b53": "ArkaOS module key",
}

MODULE_CERT = ROOT / "keys" / "nizho-kmod.der"
MODULE_CERT_CN = "Nizho kernel module signing key"
TEST_MODULE_CERT = ROOT / "keys" / "nizho-kmod-test.der"
TEST_MODULE_CERT_CN = "Nizho TEST kernel module signing key"
MODULE_ONLY_EKU = "1.3.6.1.4.1.2312.16.1.2"
IMAGES = ("ghcr.io/nizho-os/nizho", "ghcr.io/nizho-os/nizho-nvidia")


def cert_public_key(path):
    pem = subprocess.run(["openssl", "x509", "-inform", "DER", "-in", str(path), "-noout", "-pubkey"],
                         capture_output=True, check=True).stdout
    return subprocess.run(["openssl", "pkey", "-pubin", "-outform", "DER"], input=pem, capture_output=True,
                          check=True).stdout


def module_cert_problems(path, cn=MODULE_CERT_CN):
    """What is wrong with a kernel-module certificate (DER), as a list of plain lines."""
    def x509(*args):
        return subprocess.run(["openssl", "x509", "-inform", "DER", "-in", str(path), "-noout", *args],
                              capture_output=True, text=True)
    subject = x509("-subject", "-nameopt", "RFC2253")
    if subject.returncode != 0:
        return ["it is not a DER certificate"]
    problems = []
    if subject.stdout.strip() != f"subject=CN={cn}":
        problems.append(f"the subject is not CN={cn}: {subject.stdout.strip()}")
    text_form = x509("-text").stdout
    if MODULE_ONLY_EKU not in text_form:
        problems.append("the module-only key usage is missing")
    if "CA:FALSE" not in text_form:
        problems.append("it is not marked CA:FALSE")
    public = subprocess.run(["openssl", "pkey", "-pubin", "-outform", "DER"],
                            input=x509("-pubkey").stdout.encode(), capture_output=True, check=True).stdout
    for data in (Path(path).read_bytes(), public):
        digest = hashlib.sha256(data).hexdigest()
        if digest in RETIRED_KEYS:
            problems.append(f"it is the retired {RETIRED_KEYS[digest]}")
    return problems


def module_cert_strength_problems(path):
    """The key size and lifetime keys/README.md asks for. Kept apart from module_cert_problems so
    that the throwaway certificates of the tests below can stay small and quick to make."""
    def x509(*args):
        return subprocess.run(["openssl", "x509", "-inform", "DER", "-in", str(path), "-noout", *args],
                              capture_output=True, text=True).stdout
    problems = []
    if "Public-Key: (4096 bit)" not in x509("-text"):
        problems.append("the key is not RSA 4096")
    from datetime import datetime
    dates = dict(line.split("=", 1) for line in x509("-dates").splitlines() if "=" in line)
    try:
        start, end = (datetime.strptime(dates[k].strip(), "%b %d %H:%M:%S %Y %Z") for k in ("notBefore", "notAfter"))
        if (end - start).days > 3660:
            problems.append(f"it is valid for {(end - start).days} days, more than about 10 years")
    except (KeyError, ValueError):
        problems.append("its dates cannot be read")
    return problems


def text(path):
    return (ROOT / path).read_text(encoding="utf-8")


def tracked_files():
    out = subprocess.run(["git", "ls-files", "-z"], cwd=ROOT, capture_output=True, check=True).stdout
    return [f for f in out.decode().split("\0") if f]


def public_key_der(path):
    return subprocess.run(["openssl", "pkey", "-pubin", "-in", str(path), "-outform", "DER"],
                          capture_output=True, check=True).stdout


class SetupTests(unittest.TestCase):
    def test_workflows_run_on_the_default_branch(self):
        # The new repository's default branch is main. A leftover "master" means builds never start.
        for name in ("image.yml", "pages.yml"):
            body = text(f".github/workflows/{name}")
            self.assertNotIn("master", body, f"{name} still mentions master")

    def test_publish_and_sign_steps_are_gated_on_main(self):
        body = text(".github/workflows/image.yml")
        gates = re.findall(r"if:\s*github\.ref == 'refs/heads/(\w+)'", body)
        self.assertGreaterEqual(len(gates), 4, "the push, sign and verify steps should each be gated")
        self.assertEqual(set(gates), {"main"})

    def test_public_key_is_a_p256_key(self):
        out = subprocess.run(["openssl", "pkey", "-pubin", "-in", str(ROOT / "cosign.pub"), "-noout", "-text"],
                             capture_output=True, text=True, check=True).stdout
        self.assertIn("256 bit", out)
        self.assertIn("prime256v1", out)

    def test_public_key_is_not_a_retired_key(self):
        digest = hashlib.sha256(public_key_der(ROOT / "cosign.pub")).hexdigest()
        self.assertNotIn(digest, RETIRED_KEYS, f"cosign.pub is the retired {RETIRED_KEYS.get(digest)}")

    def test_no_private_key_is_tracked(self):
        for f in tracked_files():
            self.assertFalse(f.endswith((".key", "cosign.key")), f"{f} looks like a private key")
            path = ROOT / f
            if path.is_file() and path.stat().st_size < 4096:
                head = path.read_text(errors="ignore")[:80]
                self.assertNotIn("ENCRYPTED SIGSTORE PRIVATE KEY", head, f"{f} holds a private key")

    def test_private_keys_are_ignored(self):
        for name in (".gitignore", ".containerignore"):
            ignore = text(name)
            for pattern in ("*.priv", "*.pem", "*.key"):
                self.assertIn(pattern, ignore, name)
        self.assertIn("cosign.key", text(".gitignore"))

    def test_no_module_private_key_is_tracked(self):
        for f in tracked_files():
            self.assertFalse(f.endswith((".priv", ".pem")), f"{f} looks like a private key")
            path = ROOT / f
            if path.is_file() and path.stat().st_size < 8192:
                data = path.read_bytes()
                self.assertFalse(data.startswith((b"-----BEGIN PRIVATE KEY", b"-----BEGIN RSA PRIVATE KEY")),
                                 f"{f} holds a private key")

    def test_the_module_certificate_is_the_one_the_images_expect(self):
        self.assertTrue(MODULE_CERT.is_file(),
                        "keys/nizho-kmod.der is missing. Create it with the openssl command in keys/README.md; "
                        "both image builds fail without it.")
        self.assertEqual(module_cert_problems(MODULE_CERT) + module_cert_strength_problems(MODULE_CERT), [])

    def test_the_test_module_certificate_is_a_separate_key(self):
        self.assertTrue(TEST_MODULE_CERT.is_file(),
                        "keys/nizho-kmod-test.der is missing. Create it with the test-pair command in "
                        "keys/README.md; the NVIDIA build of a test branch fails without it.")
        self.assertEqual(module_cert_problems(TEST_MODULE_CERT, TEST_MODULE_CERT_CN)
                         + module_cert_strength_problems(TEST_MODULE_CERT), [])
        if MODULE_CERT.is_file():
            self.assertNotEqual(cert_public_key(TEST_MODULE_CERT), cert_public_key(MODULE_CERT),
                                "the test certificate holds the release key")

    def test_only_the_two_certificates_are_in_keys(self):
        tracked = sorted(f for f in tracked_files() if f.startswith("keys/"))
        for f in tracked:
            self.assertIn(f, ("keys/README.md", "keys/nizho-kmod.der", "keys/nizho-kmod-test.der"))

    def test_the_default_image_carries_the_module_certificate(self):
        containerfile = text("Containerfile")
        self.assertIn("COPY keys/nizho-kmod.der /usr/share/nizho/keys/nizho-kmod.der\n", containerfile)
        self.assertNotIn("COPY keys/ ", containerfile, "the test certificate must not ride along")
        self.assertIn("test -s /usr/share/nizho/keys/nizho-kmod.der", containerfile)

    def test_installed_systems_trust_the_key_in_the_repository(self):
        containerfile = text("Containerfile")
        self.assertIn("COPY cosign.pub /etc/pki/containers/nizho.pub", containerfile)
        self.assertIn('"keyPath": "/etc/pki/containers/nizho.pub"', containerfile)
        self.assertIn('"type": "matchRepository"', containerfile)
        self.assertIn('for n in ("nizho", "nizho-nvidia")', containerfile)

    def test_both_images_have_a_signature_location(self):
        registries = text("system/containers/nizho.yaml")
        for image in IMAGES:
            self.assertIn(f"  {image}:\n    use-sigstore-attachments: true", registries)

    def test_the_policy_step_trusts_both_images_with_the_nizho_key(self):
        """Run the Containerfile's own Python on a stand-in policy.json."""
        containerfile = text("Containerfile")
        code = re.search(r"^RUN python3 -c '(import json, os; p=\"/etc/containers/policy\.json\".*?)'$",
                         containerfile, re.M | re.S).group(1).replace("\\\n", "")
        with tempfile.TemporaryDirectory() as tmp:
            policy = Path(tmp) / "policy.json"
            policy.write_text('{"default": [{"type": "insecureAcceptAnything"}]}')
            subprocess.run([sys.executable, "-I", "-c", code.replace("/etc/containers/policy.json", str(policy))],
                           check=True)
            import json
            docker = json.loads(policy.read_text())["transports"]["docker"]
        self.assertEqual(set(docker), set(IMAGES))
        for image in IMAGES:
            self.assertEqual(docker[image], [{"type": "sigstoreSigned", "keyPath": "/etc/pki/containers/nizho.pub",
                                              "signedIdentity": {"type": "matchRepository"}}])

    def test_policy_scope_matches_the_published_image(self):
        images = set()
        for name in ("image.yml", "disk.yml"):
            m = re.search(r"^\s*IMAGE:\s*(\S+)", text(f".github/workflows/{name}"), re.M)
            self.assertIsNotNone(m, f"{name} has no IMAGE")
            images.add(m.group(1))
        self.assertEqual(len(images), 1, "image.yml and disk.yml publish and read different images")
        image = images.pop()
        self.assertIn(f"{image}:", text("system/containers/nizho.yaml"))
        self.assertTrue(image.startswith("ghcr.io/nizho-os/"), image)

    def test_signing_uses_the_org_secret_and_checks_its_own_work(self):
        body = text(".github/workflows/image.yml")
        self.assertIn("COSIGN_PRIVATE_KEY: ${{ secrets.SIGNING_SECRET }}", body)
        self.assertLess(body.index("cosign sign"), body.index('cosign verify --key "$verify_key"'),
                        "the signature must be verified after it is made")
        # The release key is checked against the public key installed systems trust; a
        # candidate is checked against the candidate public key, never against cosign.pub.
        self.assertIn("verify_key=cosign.pub", body)
        self.assertIn('verify_key="$RUNNER_TEMP/candidate.pub"', body)

    def test_this_check_runs_in_ci(self):
        self.assertIn("scripts/test-signing.py", text(".github/workflows/checks.yml"))


@unittest.skipUnless(shutil.which("openssl"), "openssl is not installed")
class ModuleCertificateTests(unittest.TestCase):
    """The certificate check itself, against throwaway certificates in a temporary folder."""

    @classmethod
    def setUpClass(cls):
        cls.tmp = tempfile.TemporaryDirectory()
        cls.dir = Path(cls.tmp.name)

    @classmethod
    def tearDownClass(cls):
        cls.tmp.cleanup()

    def cert(self, name, cn=MODULE_CERT_CN, eku="codeSigning," + MODULE_ONLY_EKU):
        """A certificate made the way keys/README.md says, with its key thrown away with the folder."""
        out = self.dir / f"{name}.der"
        subprocess.run(["openssl", "req", "-new", "-x509", "-newkey", "rsa:2048", "-nodes", "-sha256",
                        "-days", "1", "-subj", f"/CN={cn}/",
                        "-addext", "basicConstraints=critical,CA:FALSE", "-addext", "keyUsage=digitalSignature",
                        "-addext", f"extendedKeyUsage={eku}",
                        "-keyout", str(self.dir / f"{name}.priv"), "-outform", "DER", "-out", str(out)],
                       check=True, capture_output=True)
        return out

    def test_a_certificate_made_as_documented_passes(self):
        self.assertEqual(module_cert_problems(self.cert("good")), [])

    def test_another_name_is_refused(self):
        self.assertTrue(module_cert_problems(self.cert("name", cn="Some other key")))

    def test_a_key_that_is_not_marked_for_modules_only_is_refused(self):
        self.assertEqual(module_cert_problems(self.cert("eku", eku="codeSigning")),
                         ["the module-only key usage is missing"])

    def test_something_else_is_refused(self):
        junk = self.dir / "junk.der"
        junk.write_bytes(b"not a certificate")
        self.assertEqual(module_cert_problems(junk), ["it is not a DER certificate"])

    def test_the_documented_command_has_every_part(self):
        readme = text("keys/README.md")
        for part in (f"/CN={MODULE_CERT_CN}/", MODULE_ONLY_EKU, "CA:FALSE", "-outform DER -out keys/nizho-kmod.der",
                     "~/.config/nizho-signing/nizho-kmod.priv", "-newkey rsa:4096 ", "-days 3650 "):
            self.assertIn(part, readme)
        self.assertNotIn("36500", readme)
        self.assertNotIn("rsa:2048", readme)
        for part in (f"/CN={TEST_MODULE_CERT_CN}/", "-outform DER -out keys/nizho-kmod-test.der",
                     "~/.config/nizho-signing/nizho-kmod-test.priv"):
            self.assertIn(part, readme)
        self.assertEqual(readme.count("-newkey rsa:4096 "), 2)

    def documented_commands(self):
        blocks = re.findall(r"```sh\n(.*?)```", text("keys/README.md"), re.S)
        self.assertEqual(len(blocks), 2)
        return blocks

    def test_the_documented_commands_never_replace_a_key_that_exists(self):
        # Run for real in a pretend home and repository. Making a key again after people have
        # enrolled its certificate would lose the key they trust.
        for block, name in zip(self.documented_commands(), ("nizho-kmod", "nizho-kmod-test")):
            home, repo = Path(tempfile.mkdtemp(dir=self.dir)), Path(tempfile.mkdtemp(dir=self.dir))
            (repo / "keys").mkdir()
            small = block.replace("rsa:4096", "rsa:2048")     # quicker; the size is checked elsewhere
            env = {"PATH": os.environ["PATH"], "HOME": str(home)}
            first = subprocess.run(["bash", "-c", small], cwd=repo, env=env, capture_output=True, text=True)
            priv, cert = home / ".config/nizho-signing" / f"{name}.priv", repo / "keys" / f"{name}.der"
            self.assertIn("Made the", first.stdout, first.stderr)
            self.assertEqual(oct(priv.stat().st_mode & 0o777), "0o600")
            self.assertEqual(oct(cert.stat().st_mode & 0o777), "0o644")
            before = (priv.read_bytes(), cert.read_bytes())
            again = subprocess.run(["bash", "-c", small], cwd=repo, env=env, capture_output=True, text=True)
            self.assertIn("Nothing was made or changed", again.stdout)
            self.assertEqual((priv.read_bytes(), cert.read_bytes()), before, "an existing pair is left alone")
            # One half missing is not a reason to make the other again either.
            cert.unlink()
            subprocess.run(["bash", "-c", small], cwd=repo, env=env, capture_output=True, text=True)
            self.assertEqual(priv.read_bytes(), before[0])
            self.assertFalse(cert.exists())
            self.assertIn("Stopped", subprocess.run(["bash", "-c", small], cwd=repo, env=env, capture_output=True,
                                                    text=True).stdout)
            # In a folder without keys/ (another checkout): nothing at all is made, not even the
            # private key, so the right folder still works afterwards. In zsh too, when it is there.
            for shell in ("bash", "zsh"):
                if not shutil.which(shell):
                    continue
                home2, wrong = Path(tempfile.mkdtemp(dir=self.dir)), Path(tempfile.mkdtemp(dir=self.dir))
                env2 = {"PATH": os.environ["PATH"], "HOME": str(home2)}
                out = subprocess.run([shell, "-c", small], cwd=wrong, env=env2, capture_output=True, text=True).stdout
                self.assertIn("there is no keys folder here", out)
                self.assertIn("Nothing was made.", out)
                self.assertEqual((list(home2.rglob("*")), list(wrong.rglob("*"))), ([], []), shell)
                (wrong / "keys").mkdir()
                out = subprocess.run([shell, "-c", small], cwd=wrong, env=env2, capture_output=True, text=True).stdout
                self.assertIn("Made the", out)
                # When openssl fails, it does not claim that nothing was made.
                home3, repo3 = Path(tempfile.mkdtemp(dir=self.dir)), Path(tempfile.mkdtemp(dir=self.dir))
                (repo3 / "keys").mkdir()
                (repo3 / "keys").chmod(0o500)
                out = subprocess.run([shell, "-c", small], cwd=repo3, env={"PATH": os.environ["PATH"], "HOME": str(home3)},
                                     capture_output=True, text=True).stdout
                (repo3 / "keys").chmod(0o700)
                self.assertIn("Not finished. Check that you are in the right folder", out)
                self.assertNotIn("Nothing was made", out)
            cn = TEST_MODULE_CERT_CN if name.endswith("test") else MODULE_CERT_CN
            cert.write_bytes(before[1])
            self.assertEqual(module_cert_problems(cert, cn), [])

    def test_key_size_and_lifetime_are_checked(self):
        # Made the old way (RSA 2048, 100 years), then the documented lifetime with the small key.
        old = self.dir / "old.der"
        for days, want in (("36500", ["the key is not RSA 4096", "it is valid for 36500 days, more than about 10 years"]),
                           ("3650", ["the key is not RSA 4096"])):
            subprocess.run(["openssl", "req", "-new", "-x509", "-newkey", "rsa:2048", "-nodes", "-sha256",
                            "-days", days, "-subj", f"/CN={MODULE_CERT_CN}/",
                            "-keyout", str(self.dir / "old.priv"), "-outform", "DER", "-out", str(old)],
                           check=True, capture_output=True)
            self.assertEqual(module_cert_strength_problems(old), want)

    def test_the_readme_says_what_the_key_can_do_and_where_it_may_go(self):
        readme = " ".join(text("keys/README.md").split())
        for words in ("A kernel module has full control of the computer.",
                      "A leaked key cannot be withdrawn remotely: each owner has to remove it",
                      "tells shim not to accept the key for boot loaders. The kernel does not apply this limit",
                      "Its end date does not remove an enrolled key",
                      "| `nvidia-candidate` | `test/**` | `nizho-kmod-test.priv`, the test key |",
                      "| `nvidia-release` | `main` | `nizho-kmod.priv`, the release key |",
                      "Never put the release key into `nvidia-candidate`.",
                      "Each must be set up with a required reviewer and without administrator bypass.",
                      "Neither has a reviewer. A key in `candidate`, or in a repository secret, could be read by "
                      "anyone who can push a `test/` branch.",
                      "Never put a `MODSIGN_KEY` into the `candidate` or `release` environments or into a repository secret."):
            self.assertIn(words, readme)
        for gone in ("Those have no reviewer", "because computers enrol one certificate",
                     "so that no workflow run gets the key before a person has approved that run"):
            self.assertNotIn(gone, readme)
        self.assertNotIn("kernel modules only", readme)


@unittest.skipUnless(shutil.which("cosign") and shutil.which("openssl"), "cosign is not installed")
class RoundTripTests(unittest.TestCase):
    """A throwaway key proves the signing tool and the key format work together. Nothing here touches a registry."""

    @classmethod
    def setUpClass(cls):
        cls.tmp = tempfile.TemporaryDirectory()
        cls.dir = Path(cls.tmp.name)
        cls.env = {**os.environ, "COSIGN_PASSWORD": ""}
        cls.make_key(cls.dir / "a")
        cls.make_key(cls.dir / "b")
        cls.blob = cls.dir / "payload.txt"
        cls.blob.write_text("a Nizho image digest would go here\n")
        sign = subprocess.run(["cosign", "sign-blob", "--yes", "--key", str(cls.dir / "a" / "cosign.key"),
                               "--bundle", str(cls.dir / "payload.bundle"), str(cls.blob)],
                              env=cls.env, capture_output=True, text=True)
        assert sign.returncode == 0, sign.stderr

    @classmethod
    def tearDownClass(cls):
        cls.tmp.cleanup()

    @classmethod
    def make_key(cls, folder):
        folder.mkdir()
        done = subprocess.run(["cosign", "generate-key-pair"], cwd=folder, env=cls.env,
                              capture_output=True, text=True)
        assert done.returncode == 0, done.stderr

    def verify(self, pub, blob=None):
        return subprocess.run(["cosign", "verify-blob", "--key", str(pub), "--bundle",
                               str(self.dir / "payload.bundle"), str(blob or self.blob)],
                              env=self.env, capture_output=True, text=True)

    def test_a_signature_checks_out_with_its_own_public_key(self):
        self.assertEqual(self.verify(self.dir / "a" / "cosign.pub").returncode, 0)

    def test_a_different_key_does_not_verify_it(self):
        self.assertNotEqual(self.verify(self.dir / "b" / "cosign.pub").returncode, 0)

    def test_a_changed_file_does_not_verify(self):
        tampered = self.dir / "tampered.txt"
        tampered.write_text("a different payload\n")
        self.assertNotEqual(self.verify(self.dir / "a" / "cosign.pub", tampered).returncode, 0)

    def test_generated_public_key_has_the_shape_the_repository_expects(self):
        out = subprocess.run(["openssl", "pkey", "-pubin", "-in", str(self.dir / "a" / "cosign.pub"), "-noout",
                              "-text"], capture_output=True, text=True, check=True).stdout
        self.assertIn("prime256v1", out)


if __name__ == "__main__":
    sys.exit(unittest.main(verbosity=1))
