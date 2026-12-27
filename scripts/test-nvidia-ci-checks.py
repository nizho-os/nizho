#!/usr/bin/env python3
"""Which module key a build may use, and which commit it may build: the checks of
nvidia/ci/check-module-key.sh, nvidia/ci/check-revision.sh, and the key parts of
nvidia/kmod-prepare.sh and nvidia/check-image.sh.

    python3 -I scripts/test-nvidia-ci-checks.py

Keys are throwaway ones, made in a temporary folder and deleted with it. skopeo and gh are
fakes: no registry and no GitHub is contacted, and nothing is built.
"""
import json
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
SHA, OLD, NEW = "a" * 40, "b" * 40, "c" * 40


def bash(script, *args, env=None, stdin=None):
    return subprocess.run(["bash", str(script), *map(str, args)], capture_output=True, text=True,
                          env={"PATH": os.environ["PATH"], **(env or {})}, input=stdin)


@unittest.skipUnless(shutil.which("openssl"), "needs openssl")
class KeyKindTest(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.tmp = tempfile.TemporaryDirectory(prefix="nizho-kind-test-")
        cls.dir = Path(cls.tmp.name)
        cls.release_key, cls.release = cls.make("release", CN)
        cls.test_key, cls.test = cls.make("test", TEST_CN)
        cls.stranger_key, _ = cls.make("stranger", CN)

    @classmethod
    def tearDownClass(cls):
        cls.tmp.cleanup()

    @classmethod
    def make(cls, name, cn):
        key, cert = cls.dir / f"{name}.priv", cls.dir / f"{name}.der"
        subprocess.run(["openssl", "req", "-new", "-x509", "-newkey", "rsa:2048", "-nodes", "-sha256", "-days", "1",
                        "-subj", f"/CN={cn}/", "-keyout", str(key), "-outform", "DER", "-out", str(cert)],
                       check=True, capture_output=True)
        return key, cert

    def keys(self, release=None, test=None):
        """A keys/ folder holding these two certificates under their repository names."""
        folder = Path(tempfile.mkdtemp(dir=self.dir))
        for name, cert in (("nizho-kmod.der", release or self.release), ("nizho-kmod-test.der", test or self.test)):
            if cert != "none":
                shutil.copy(cert, folder / name)
        return folder

    # ---- nvidia/ci/check-module-key.sh: on the runner, before the key reaches a build

    def gate(self, kind, key, keys=None):
        return bash(NVIDIA / "ci" / "check-module-key.sh", kind, keys or self.keys(), stdin=Path(key).read_text())

    def test_each_environment_takes_only_its_own_key(self):
        for kind, key, cert in (("release", self.release_key, self.release), ("test", self.test_key, self.test)):
            result = self.gate(kind, key)
            self.assertEqual(result.returncode, 0, result.stderr)
            want = subprocess.run(["sha256sum", str(cert)], capture_output=True, text=True).stdout.split()[0]
            self.assertEqual(result.stdout.strip(), want, "prints the certificate's hash for the image label")

    def test_the_release_key_in_the_test_environment_stops_the_run(self):
        result = self.gate("test", self.release_key)
        self.assertEqual(result.returncode, 1)
        self.assertIn("is the release module key", result.stderr)
        self.assertIn("A test build takes only the test key. Nothing was built.", result.stderr)
        self.assertIn("it may have been read: make a new one", result.stderr)
        self.assertEqual(result.stdout, "")

    def test_the_test_key_in_the_release_environment_stops_the_run(self):
        result = self.gate("release", self.test_key)
        self.assertEqual(result.returncode, 1)
        self.assertIn("is the test module key", result.stderr)
        self.assertNotIn("make a new one", result.stderr)

    def test_a_key_that_belongs_to_neither_certificate_stops_the_run(self):
        for kind in ("release", "test"):
            result = self.gate(kind, self.stranger_key)
            self.assertEqual(result.returncode, 1)
            self.assertIn("is not the private half of", result.stderr)

    def test_swapped_shared_or_missing_certificates_stop_the_run(self):
        cases = ((dict(release=self.test), "release", self.test_key, "is not the release certificate"),
                 (dict(test=self.release), "test", self.release_key, "is not the test certificate"),
                 (dict(release="none"), "release", self.release_key, "is missing"),
                 (dict(test="none"), "test", self.test_key, "is missing"))
        for kwargs, kind, key, words in cases:
            result = self.gate(kind, key, self.keys(**kwargs))
            self.assertEqual(result.returncode, 1, kwargs)
            self.assertIn(words, result.stderr)
        # One key behind both names: a "test" key that is really the release key.
        shared = self.dir / "shared.der"
        subprocess.run(["openssl", "req", "-new", "-x509", "-key", str(self.release_key), "-sha256", "-days", "1",
                        "-subj", f"/CN={TEST_CN}/", "-outform", "DER", "-out", str(shared)],
                       check=True, capture_output=True)
        for kind in ("release", "test"):
            result = self.gate(kind, self.release_key, self.keys(test=shared))
            self.assertEqual(result.returncode, 1, kind)
            self.assertIn("hold the same key", result.stderr)

    def test_no_key_a_bad_key_and_a_bad_kind_stop_the_run(self):
        script = NVIDIA / "ci" / "check-module-key.sh"
        for stdin in ("", "\n", "not a key\n"):
            result = bash(script, "release", self.keys(), stdin=stdin)
            self.assertEqual(result.returncode, 1)
            self.assertIn("not a private key", result.stderr)
        for kind in ("", "candidate", "production"):
            self.assertEqual(bash(script, kind, self.keys(), stdin=self.release_key.read_text()).returncode, 1)

    def test_the_key_never_appears_in_the_output(self):
        result = self.gate("test", self.release_key)
        body = "".join(self.release_key.read_text().splitlines()[1:3])
        self.assertNotIn(body, result.stdout + result.stderr)

    # ---- nvidia/kmod-prepare.sh: which certificate the build stages take

    def prepare(self, kind, keys=None):
        root = Path(tempfile.mkdtemp(dir=self.dir))
        env = {"NIZHO_KMOD_KEYS": str(keys or self.keys()), "NIZHO_KMOD_ROOT": str(root), "NIZHO_KMOD_ONLY_KEY": "1"}
        if kind is not None:
            env["MODULE_KEY"] = kind
        return bash(NVIDIA / "kmod-prepare.sh", env=env), root

    def test_the_build_takes_the_certificate_of_its_kind(self):
        for kind, cert in (("release", self.release), ("test", self.test)):
            result, root = self.prepare(kind)
            self.assertEqual(result.returncode, 0, result.stderr)
            self.assertEqual((root / "module-cert.der").read_bytes(), cert.read_bytes())
            self.assertEqual((root / "module-key-kind").read_text(), kind + "\n")

    def test_the_build_stops_without_a_kind_or_with_a_certificate_of_the_other_kind(self):
        for kind in (None, "", "candidate"):
            result, root = self.prepare(kind)
            self.assertNotEqual(result.returncode, 0, kind)
            self.assertEqual(list(root.iterdir()), [])
        for kind, keys in (("release", self.keys(release=self.test)), ("test", self.keys(test=self.release)),
                           ("test", self.keys(test="none"))):
            result, root = self.prepare(kind, keys)
            self.assertNotEqual(result.returncode, 0, kind)
            self.assertEqual(list(root.iterdir()), [])

    # ---- nvidia/check-image.sh: what the finished image carries

    def image(self, kind, module_cert, enrolled=None, said=None, extra=()):
        """A pretend image: its module certificate, the default image's copy, build-info.json and
        any other files as (path, source)."""
        root = Path(tempfile.mkdtemp(dir=self.dir))
        for path, src in (("usr/share/nizho-nvidia/module-cert.der", module_cert),
                          ("usr/share/nizho/keys/nizho-kmod.der", enrolled or self.release), *extra):
            (root / path).parent.mkdir(parents=True, exist_ok=True)
            shutil.copy(src, root / path)
        (root / "usr/share/nizho-nvidia/build-info.json").write_text(
            '{"base": "x@sha256:1", "module_key": "%s"}\n' % (said or kind))
        return bash(NVIDIA / "check-image.sh", env={"MODULE_KEY": kind, "NIZHO_CHECK_ROOT": str(root),
                                                    "NIZHO_CHECK_ONLY_KEY": "1"})

    def test_a_release_image_with_the_release_certificate_passes(self):
        result = self.image("release", self.release)
        self.assertEqual(result.returncode, 0, result.stderr)

    def test_a_release_image_signed_for_the_test_certificate_fails(self):
        result = self.image("release", self.test)
        self.assertEqual(result.returncode, 1)
        self.assertIn("is not the release one", result.stderr)

    def test_a_release_image_that_contains_the_test_certificate_fails(self):
        for path in ("usr/share/nizho/keys/nizho-kmod-test.der", "usr/share/nizho/keys/other-name.der",
                     "usr/share/nizho-nvidia/spare.crt", "etc/pki/mok/x.cer"):
            result = self.image("release", self.release, extra=((path, self.test),))
            self.assertEqual(result.returncode, 1, path)
            self.assertIn("a release build contains the test certificate", result.stderr)
        # Even an empty file under the test key's name.
        empty = self.dir / "empty"
        empty.write_text("")
        result = self.image("release", self.release, extra=(("usr/share/nizho/keys/nizho-kmod-test.priv", empty),))
        self.assertEqual(result.returncode, 1)

    def test_a_release_image_must_carry_the_certificate_the_default_image_enrols(self):
        _, other = self.make("other-release", CN)
        result = self.image("release", other)
        self.assertEqual(result.returncode, 1)
        self.assertIn("is not the one the default image enrols", result.stderr)

    def test_a_test_image_says_that_it_is_one(self):
        result = self.image("test", self.test)
        self.assertEqual(result.returncode, 0, result.stderr)
        for kwargs, words in ((dict(module_cert=self.release), "is not the test one"),
                              (dict(module_cert=self.test, said="release"), "does not say that this is a test build")):
            result = self.image("test", **kwargs)
            self.assertEqual(result.returncode, 1, kwargs)
            self.assertIn(words, result.stderr)
        self.assertEqual(self.image("release", self.release, said="test").returncode, 1)
        self.assertEqual(self.image("", self.release).returncode, 1, "the kind must be named")


SKOPEO = r"""#!/bin/bash
echo "skopeo $*" >> "$T/log"
ref=${!#}
case "$1" in
    list-tags) [ -f "$T/tags" ] || exit 1; cat "$T/tags" ;;
    inspect)
        f="$T/rev-$(printf '%s' "$ref" | tr -c 'a-zA-Z0-9' _)"
        [ -f "$f" ] || exit 1
        cat "$f" ;;
esac
"""
GH = '#!/bin/bash\necho "gh $*" >> "$T/log"\n[ -f "$T/compare" ] || exit 1\ncat "$T/compare"\n'
BASE = "ghcr.io/nizho-os/nizho@sha256:1234"
IMAGE = "ghcr.io/nizho-os/nizho-nvidia"


class RevisionTest(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory(prefix="nizho-rev-test-")
        self.dir = Path(self.tmp.name)
        self.addCleanup(self.tmp.cleanup)
        for name, body in (("skopeo", SKOPEO), ("gh", GH)):
            (self.dir / name).write_text(body)
            (self.dir / name).chmod(0o755)

    def revision(self, ref, value):
        name = "rev-" + "".join(c if c.isalnum() else "_" for c in "docker://" + ref)
        (self.dir / name).write_text(value + "\n" if value else "\n")

    def run_check(self, *args):
        env = {"PATH": f"{self.dir}:{os.environ['PATH']}", "T": str(self.dir), "GITHUB_REPOSITORY": "nizho-os/nizho"}
        result = subprocess.run(["bash", str(NVIDIA / "ci" / "check-revision.sh"), *args], env=env,
                                capture_output=True, text=True)
        log = (self.dir / "log").read_text() if (self.dir / "log").exists() else ""
        return result, log

    def test_a_base_built_from_this_commit_passes(self):
        self.revision(BASE, SHA)
        result, _ = self.run_check("base", BASE, SHA)
        self.assertEqual(result.returncode, 0, result.stderr)

    def test_a_base_built_from_another_commit_is_refused(self):
        # The tag sha-<7> pointed at an older image that still has a good signature.
        self.revision(BASE, OLD)
        result, _ = self.run_check("base", BASE, SHA)
        self.assertEqual(result.returncode, 1)
        self.assertIn(f"was built from {OLD}, not from {SHA}", result.stderr)
        self.assertIn("Nothing was built.", result.stderr)

    def test_a_base_that_does_not_say_or_cannot_be_read_is_refused(self):
        self.revision(BASE, "")
        self.assertEqual(self.run_check("base", BASE, SHA)[0].returncode, 1)
        (self.dir / "log").unlink()
        os.remove(next(self.dir.glob("rev-*")))
        self.assertEqual(self.run_check("base", BASE, SHA)[0].returncode, 1)
        self.assertEqual(self.run_check("base", BASE, SHA[:7])[0].returncode, 1, "a short commit id is not compared")

    def tags(self, *names):
        (self.dir / "tags").write_text('{\n    "Tags": [\n' + ",\n".join(f'        "{n}"' for n in names) + "\n    ]\n}\n")

    def test_a_first_release_passes(self):
        self.tags("candidate", "candidate-abc1234", "latest-but-not")
        result, log = self.run_check("newer", IMAGE, SHA)
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertNotIn("gh ", log)

    def test_a_newer_commit_and_the_same_commit_pass(self):
        self.tags("latest", "sha-bbbbbbb")
        self.revision(IMAGE + ":latest", OLD)
        (self.dir / "compare").write_text("ahead\n")
        result, log = self.run_check("newer", IMAGE, SHA)
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertIn(f"gh api repos/nizho-os/nizho/compare/{OLD}...{SHA} --jq .status", log)
        self.revision(IMAGE + ":latest", SHA)
        (self.dir / "compare").unlink()
        self.assertEqual(self.run_check("newer", IMAGE, SHA)[0].returncode, 0, "the weekly rebuild of one commit")

    def test_an_older_commit_never_becomes_latest(self):
        # An old Image run started again on main: its commit is behind the one latest was built from.
        self.tags("latest")
        self.revision(IMAGE + ":latest", NEW)
        for status in ("behind", "diverged", "identical", ""):
            (self.dir / "compare").write_text(status + "\n")
            result, _ = self.run_check("newer", IMAGE, SHA)
            self.assertEqual(result.returncode, 1, status)
            self.assertIn("An older build must not become latest.", result.stderr)

    def test_no_clear_answer_is_refused(self):
        self.assertEqual(self.run_check("newer", IMAGE, SHA)[0].returncode, 1, "the tags cannot be listed")
        self.tags("latest")
        self.assertEqual(self.run_check("newer", IMAGE, SHA)[0].returncode, 1, "latest cannot be read")
        self.revision(IMAGE + ":latest", "")
        self.assertEqual(self.run_check("newer", IMAGE, SHA)[0].returncode, 1, "latest does not say")
        self.revision(IMAGE + ":latest", NEW)
        self.assertEqual(self.run_check("newer", IMAGE, SHA)[0].returncode, 1, "GitHub does not answer")
        self.assertEqual(self.run_check("sideways", IMAGE, SHA)[0].returncode, 1)


class SplitTest(unittest.TestCase):
    """The step that splits the image into layers: which earlier image it reads, and with which key."""
    REPO = "ghcr.io/nizho-os/nizho-nvidia"

    def policy(self, rules):
        signed = [{"type": "sigstoreSigned", "keyPath": "/etc/pki/containers/nizho.pub",
                   "signedIdentity": {"type": "matchRepository"}}]
        return {"default": [{"type": "reject"}],
                "transports": {"docker": {"ghcr.io/nizho-os/nizho": signed, self.REPO: rules or signed}}}

    def run_policy(self, policy):
        return subprocess.run([sys.executable, "-I", str(NVIDIA / "ci/split-policy.py"), self.REPO, "/run/earlier.pub"],
                              input=json.dumps(policy), capture_output=True, text=True)

    def test_only_the_key_of_the_nvidia_image_changes(self):
        before = self.policy(None)
        r = self.run_policy(before)
        self.assertEqual(r.returncode, 0, r.stderr)
        after = json.loads(r.stdout)
        self.assertEqual(after["transports"]["docker"][self.REPO],
                         [{"type": "sigstoreSigned", "keyPath": "/run/earlier.pub",
                           "signedIdentity": {"type": "matchRepository"}}])
        after["transports"]["docker"][self.REPO] = before["transports"]["docker"][self.REPO]
        self.assertEqual(after, before)

    def test_a_policy_that_does_not_require_a_signature_stops_the_run(self):
        self.assertNotEqual(self.run_policy(self.policy([{"type": "insecureAcceptAnything"}])).returncode, 0)

    def test_every_try_names_an_earlier_build(self):
        step = (ROOT / ".github/workflows/nvidia.yml").read_text().split("- name: Split into small layers")[1]
        step = step.split("- name: ")[0]
        self.assertIn('--previous-build="docker://$IMAGE:$1"', step)
        calls = [line.strip() for line in step.splitlines() if line.strip().startswith("split ")]
        self.assertEqual(calls, ['split "$BEFORE" || {', "split no-earlier-build"])


if __name__ == "__main__":
    sys.exit(unittest.main(verbosity=1))
