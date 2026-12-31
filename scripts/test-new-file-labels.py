#!/usr/bin/env python3
"""Test scripts/new-file-labels.sh with a fake registry and a fake podman, offline.

    python3 -I scripts/test-new-file-labels.py

What runs inside the container (matchpathcon, setfiles) is not covered here. Whatever goes wrong, the build goes on.
"""
import io
import json
import os
import subprocess
import tarfile
import tempfile
import unittest
from pathlib import Path

SCRIPT = Path(__file__).resolve().parent / "new-file-labels.sh"
FAKES = {
    "skopeo": 'cat "$FAKE/manifest" 2>/dev/null',
    "curl": 'case "$*" in *token*) echo \'{"token":"t"}\' ;; *blobs/sha256:right) cat "$FAKE/layer" ;; *) exit 22 ;; esac',
    "sudo": 'exec "$@"',
    "podman": 'cat > "$FAKE/got"; printf %s "$FAKE_FOUND"; exit "${FAKE_EXIT:-0}"',
}
OBJECT = "sysroot/ostree/repo/objects/7a/de8f.file"


class NewFileLabelsTest(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.dir = Path(tmp.name)
        (self.dir / "tmp").mkdir()
        for name, body in FAKES.items():
            (self.dir / name).write_text(f"#!/bin/bash\n{body}\n")
            (self.dir / name).chmod(0o755)
        self.manifest("rpmostree-unpackaged-content")
        self.layer("etc/selinux/targeted/policy/policy.35")

    def manifest(self, component):
        layers = [{"digest": "sha256:other"}, {"digest": "sha256:wrong", "annotations": {"ostree.components": "bash,bootc"}},
                  {"digest": "sha256:right", "annotations": {"ostree.components": f"initramfs,{component}"}}]
        (self.dir / "manifest").write_text(json.dumps({"layers": layers}))

    def layer(self, policy):
        """The policy as it is in the public image: a hard link to an object that comes before it."""
        with tarfile.open(self.dir / "layer", "w:gz") as tar:
            entry = tarfile.TarInfo(OBJECT)
            entry.size = 10
            tar.addfile(entry, io.BytesIO(b"the policy"))
            link = tarfile.TarInfo(policy)
            link.type, link.linkname = tarfile.LNKTYPE, OBJECT
            tar.addfile(link)

    def run_script(self, found="", **extra):
        env = {"PATH": f"{self.dir}:{os.environ['PATH']}", "TMPDIR": str(self.dir / "tmp"), "FAKE": str(self.dir), "FAKE_FOUND": found, **extra}
        result = subprocess.run(["bash", str(SCRIPT), "ghcr.io/o/n", "new"], env=env, capture_output=True, text=True, timeout=60)
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(list((self.dir / "tmp").iterdir()), [], "something was left behind")
        return result.stdout

    def test_no_new_label_is_no_warning(self):
        self.assertEqual(self.run_script(), "No file label that ghcr.io/o/n:latest does not know.\n")
        self.assertEqual((self.dir / "got").read_text(), "the policy")

    def test_new_labels_are_named_in_one_warning(self):
        out = self.run_script("system_u:object_r:a_t:s0\nsystem_u:object_r:b_t:s0\n")
        self.assertEqual(out.count("\n"), 1, out)
        self.assertTrue(out.startswith("::warning::New SELinux file labels: system_u:object_r:a_t:s0 system_u:object_r:b_t:s0 - "), out)

    def test_when_nothing_could_be_compared_it_says_so_and_the_build_goes_on(self):
        def gone(name):
            (self.dir / name).unlink()
        cases = {"registry down": lambda: gone("manifest"), "other layers": lambda: self.manifest("glibc"),
                 "broken layer": lambda: (self.dir / "layer").write_bytes(b"x"), "no policy": lambda: self.layer("etc/other")}
        for name, spoil in cases.items():
            with self.subTest(name):
                self.setUp()
                spoil()
                self.assertIn("::warning::File labels were not compared with ghcr.io/o/n:latest: ", self.run_script())
        self.setUp()
        self.assertIn("were not compared", self.run_script("half", FAKE_EXIT="4"))


if __name__ == "__main__":
    unittest.main()
