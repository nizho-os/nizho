#!/usr/bin/env python3
"""Downloads in the image builds are tried again (scripts/retry.sh, scripts/pull-bases.sh), and nothing else is.

The commands are stand-ins: nothing is downloaded and nothing waits for real."""
import os
import re
import subprocess
import tempfile
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
RETRY = ROOT / "scripts/retry.sh"
BASES = ROOT / "scripts/pull-bases.sh"
# What the registries and mirrors really said in the runs of 17 to 25 December 2026.
ECR = "toomanyrequests: Data limit exceeded"
MIRROR = 'Failed to download metadata (metalink: "https://mirrors.fedoraproject.org/metalink?repo=updates-released-source-f44&arch=x86_64") for repository "updates-source": Usable URL not found'


class Case(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.dir = Path(tmp.name)
        self.bin = self.dir / "bin"
        self.bin.mkdir()
        self.tool("sleep", 'echo "$1" >> "$T/waits"')

    def tool(self, name, body):
        path = self.bin / name
        path.write_text(f"#!/bin/bash\n{body}\n")
        path.chmod(0o755)

    def lines(self, name):
        path = self.dir / name
        return path.read_text().splitlines() if path.exists() else []

    def run_it(self, *argv, **env):
        return subprocess.run(argv, capture_output=True, text=True, timeout=60, cwd=self.dir,
                              env={"PATH": f"{self.bin}:/usr/bin:/bin", "T": str(self.dir), "TMPDIR": str(self.dir), **env})


class Retry(Case):
    def flaky(self, fails, says=MIRROR, code=1):
        self.tool("get", f'''echo "$*" >> "$T/calls"
[ "$(wc -l < "$T/calls")" -gt {fails} ] && {{ echo the file; exit 0; }}
echo '{says}' >&2; exit {code}''')

    def test_two_bad_answers_then_a_good_one(self):
        self.flaky(2)
        r = self.run_it("bash", str(RETRY), "get", "a b", "c")
        self.assertEqual((r.returncode, r.stdout), (0, "the file\n"))
        self.assertEqual(self.lines("calls"), ["a b c"] * 3)
        self.assertEqual(self.lines("waits"), ["20", "40"])
        # GitHub shows a line that begins like this at the top of the run.
        warnings = [l for l in r.stderr.splitlines() if l.startswith("::warning::")]
        self.assertEqual(len(warnings), 2, r.stderr)
        self.assertIn("try 1 of 5", warnings[0])
        self.assertIn("in 20 s", warnings[0])
        self.assertIn("Usable URL not found", r.stderr)

    def test_a_good_answer_at_once_says_nothing(self):
        self.flaky(0)
        r = self.run_it("bash", str(RETRY), "get")
        self.assertEqual((r.returncode, r.stderr, self.lines("waits")), (0, "", []))

    def test_it_ends(self):
        self.flaky(99, code=7)
        r = self.run_it("bash", str(RETRY), "get")
        self.assertEqual(r.returncode, 7)
        self.assertEqual(len(self.lines("calls")), 5)
        self.assertEqual(self.lines("waits"), ["20", "40", "80", "160"])
        self.assertIn("::error::", r.stderr)

    def test_a_wrong_signature_or_checksum_is_final(self):
        for says in ("Digest did not match, expected sha256:aa, got sha256:bb",
                     "Source image rejected: A signature was required, but no signature exists",
                     "Downloading successful, but checksum doesn t match. Calculated: aa(sha256)  Expected: bb(sha256)",
                     "OpenPGP check for package tree-2.fc44 (/var/cache/tree.rpm) from repo fedora has failed: Problem occurred when opening the package.",
                     "Error: GPG check FAILED", "Hash Sum mismatch",
                     "Manifest does not match provided manifest digest sha256:aa",
                     "signature verification failed: [openpgp: invalid signature: RSA verification failure]",
                     "W: GPG error: http://x noble InRelease: The following signatures were invalid: EXPKEYSIG 871920D1991BC93C"):
            with self.subTest(says):
                (self.dir / "calls").unlink(missing_ok=True)
                self.flaky(2, says)
                r = self.run_it("bash", str(RETRY), "get")
                self.assertEqual(r.returncode, 65)
                self.assertEqual(len(self.lines("calls")), 1)
                self.assertIn("not tried again", r.stderr)

    def test_a_wrong_signature_named_on_standard_output_is_final_too(self):
        self.tool("get", 'echo "$*" >> "$T/calls"; echo "a line"; echo "Error: GPG check FAILED"; echo "to the log" >&2; exit 1')
        r = self.run_it("bash", str(RETRY), "get")
        self.assertEqual((r.returncode, len(self.lines("calls"))), (65, 1), r.stderr)
        # Both streams still arrive where they were sent, whole.
        self.assertEqual(r.stdout, "a line\nError: GPG check FAILED\n")
        self.assertEqual(r.stderr.splitlines()[0], "to the log")

    def test_the_commands_own_code_is_passed_on_after_the_last_try(self):
        # 65 is ours only when a signature or a checksum was named: a command that ends with 65 by itself is tried again.
        self.flaky(99, code=65)
        r = self.run_it("bash", str(RETRY), "get")
        self.assertEqual((r.returncode, len(self.lines("calls"))), (65, 5))
        self.assertNotIn("not tried again", r.stderr)

    def test_the_line_every_pull_prints_is_no_signature_problem(self):
        self.flaky(2, "Getting image source signatures")
        self.assertEqual(self.run_it("bash", str(RETRY), "get").returncode, 0)


class Bases(Case):
    FILE = """ARG FEDORA_VERSION=44
FROM public.ecr.aws/docker/library/rust:alpine AS builder
FROM --platform=linux/amd64 public.ecr.aws/docker/library/fedora:${FEDORA_VERSION} AS shell
FROM public.ecr.aws/docker/library/fedora:${FEDORA_VERSION} AS dock
FROM docker.io/library/fedora:${FEDORA_VERSION} AS ribbon
FROM scratch AS files
FROM shell AS again
FROM quay.io/fedora/fedora-bootc:${FEDORA_VERSION}
"""

    def podman(self, body):
        self.tool("podman", f'echo "$*" >> "$T/calls"\n{body}')
        (self.dir / "Containerfile").write_text(self.FILE)
        return self.run_it("bash", str(BASES), str(self.dir / "Containerfile"))

    def test_each_image_once(self):
        r = self.podman("exit 0")
        self.assertEqual(r.returncode, 0, r.stderr)
        self.assertEqual(self.lines("calls"), ["pull -q public.ecr.aws/docker/library/rust:alpine",
                                               "pull -q public.ecr.aws/docker/library/fedora:44",
                                               "pull -q docker.io/library/fedora:44",
                                               "pull -q quay.io/fedora/fedora-bootc:44"])

    def test_a_registry_that_answers_badly_twice(self):
        r = self.podman(f'''case "$*" in *rust:alpine)
  [ "$(grep -c "$*" "$T/calls")" -gt 2 ] || {{ echo "{ECR}" >&2; exit 125; }} ;; esac''')
        self.assertEqual(r.returncode, 0, r.stderr)
        self.assertEqual(self.lines("waits"), ["20", "40"])
        self.assertEqual(self.lines("calls")[:4], ["pull -q public.ecr.aws/docker/library/rust:alpine"] * 3 + ["pull -q public.ecr.aws/docker/library/fedora:44"])

    def test_a_registry_that_has_had_enough_ends_the_build(self):
        """Never another registry under the same name: a tag may stand for something else there."""
        r = self.podman(f'case "$*" in *public.ecr.aws*) echo "{ECR}" >&2; exit 125 ;; esac')
        self.assertEqual(r.returncode, 125)
        self.assertEqual(self.lines("calls"), ["pull -q public.ecr.aws/docker/library/rust:alpine"] * 5)

    def test_a_wrong_digest_is_final(self):
        r = self.podman('case "$*" in pull*) echo "Manifest does not match provided manifest digest sha256:a" >&2; exit 125 ;; esac')
        self.assertEqual(r.returncode, 65)
        self.assertEqual(len(self.lines("calls")), 1)

    def test_our_own_containerfile(self):
        self.FILE = (ROOT / "Containerfile").read_text()
        r = self.podman("exit 0")
        self.assertEqual(r.returncode, 0, r.stderr)
        self.assertEqual(len(self.lines("calls")), len(set(self.lines("calls"))))
        for call in self.lines("calls"):
            self.assertRegex(call, r"^pull -q (public\.ecr\.aws/docker/library|docker\.io/library|quay\.io/fedora)/[a-z-]+:[a-z0-9]+$")


class Dock(Case):
    """build-rpm.sh itself, with stand-ins for dnf and the rpm tools."""

    def build(self, dnf, rpmkeys='echo "Header V4 RSA/SHA256 Signature, key ID 6d9f90a6: OK"'):
        home = self.dir / "home"
        (home / "rpmbuild/SPECS").mkdir(parents=True)
        (home / "rpmbuild/SOURCES").mkdir()
        (home / "rpmbuild/RPMS/x86_64").mkdir(parents=True)
        (home / "rpmbuild/RPMS/x86_64/crystal-dock-2.rpm").touch()
        (home / "rpmbuild/SPECS/crystal-dock.spec").write_text(
            "Release:        1%{?dist}\nSource0:        x\nBuildRequires:  cmake(LayerShellQt)\n")
        build = self.dir / "build"
        build.mkdir()
        for f in (ROOT / "desktop/crystal-dock").glob("*.patch"):
            (build / f.name).touch()
        (build / "retry.sh").write_text(RETRY.read_text())
        script = (ROOT / "desktop/crystal-dock/build-rpm.sh").read_text().replace("/build/", f"{build}/").replace("cd /build\n", f"cd {build}\n")
        (build / "build-rpm.sh").write_text(script)
        self.tool("dnf", f'echo "$*" >> "$T/calls"\n{dnf}')
        self.tool("rpmkeys", f'echo "rpmkeys" >> "$T/calls"\n{rpmkeys}')
        self.tool("rpm", "exit 0")
        self.tool("rpmspec", "printf 'cmake(X)\\ngcc >= 3\\n'")
        self.tool("rpmbuild", 'echo rpmbuild >> "$T/calls"; exit "${BUILD:-0}"')
        return build

    def steps(self, build, **env):
        """Both steps of the Containerfile: "fetch", then "build"."""
        r = self.run_it("sh", str(build / "build-rpm.sh"), "fetch", HOME=str(self.dir / "home"), **env)
        return r if r.returncode else self.run_it("sh", str(build / "build-rpm.sh"), "build", f"{build}/out", HOME=str(self.dir / "home"), **env)

    FAIL_TWICE = f'''case "$*" in *download*)
  case "$*" in *downloadonly*) k=deps ;; *) k=source ;; esac; echo x >> "$T/$k"
  [ "$(wc -l < "$T/$k")" -gt 2 ] || {{ echo '{MIRROR}' >&2; exit 1; }}
  [ "$k" = deps ] || touch crystal-dock-2.16.0-1.fc44.src.rpm ;; esac'''

    def test_the_mirror_that_stopped_the_build_on_25_december(self):
        build = self.build(self.FAIL_TWICE)
        r = self.steps(build)
        self.assertEqual(r.returncode, 0, r.stderr)
        # The first question for the version's own source is asked without waiting: Fedora may not have it any more.
        self.assertEqual(self.lines("waits"), ["20"] + ["20", "40"])
        self.assertEqual(self.lines("calls").count("rpmkeys"), 1)
        # Only the download of the build's needs is tried again; installing them, where dnf checks signatures, runs once.
        calls = self.lines("calls")
        self.assertEqual([c.split("--downloadonly ")[1] for c in calls if "--downloadonly" in c], ["cmake(X) gcc >= 3 cmake(KF6WindowSystem)"] * 3)
        self.assertEqual(sum("builddep" in c for c in calls), 1)
        self.assertTrue((build / "out/crystal-dock-2.rpm").exists())

    def test_a_bad_signature_ends_it_at_once(self):
        build = self.build(self.FAIL_TWICE.replace("-gt 2", "-gt 0"), 'echo "digests SIGNATURES NOT OK"; exit 1')
        r = self.steps(build)
        self.assertNotEqual(r.returncode, 0)
        self.assertEqual((self.lines("calls").count("rpmkeys"), self.lines("waits")), (1, []))

    def test_a_build_that_fails_is_not_tried_again(self):
        build = self.build(self.FAIL_TWICE.replace("-gt 2", "-gt 0"))
        r = self.steps(build, BUILD="3")
        self.assertNotEqual(r.returncode, 0)
        self.assertEqual(self.lines("calls").count("rpmbuild"), 1)


class Use(unittest.TestCase):
    """Where the retries are, and where they must not be."""
    ALLOWED = ("podman pull", "apt-get update", "apt-get install", "skopeo inspect", "dnf install", "dnf --setopt")

    def files(self):
        for name in (".github/workflows/image.yml", ".github/workflows/live-iso.yml", "desktop/crystal-dock/build-rpm.sh",
                     "system/installer/live/build-iso.sh", "system/installer/live/Containerfile"):
            yield name, re.sub(r"\\\n\s*", " ", (ROOT / name).read_text())

    def test_only_downloads(self):
        seen = 0
        for name, body in self.files():
            for command in re.findall(r"^(?!\s*#).*retry\.sh +(?!/|\")(.+)$", body, re.M):
                if "mount" in command or command.startswith(("scripts", "desktop", "system")):
                    continue
                seen += 1
                self.assertTrue(any(a in command for a in self.ALLOWED), f"{name}: {command}")
                if command.startswith("dnf"):  # installing is where dnf checks signatures
                    self.assertRegex(command, r"--downloadonly| download ", name)
                self.assertNotRegex(command, r"cosign|sha256sum|rpmkeys|rpmbuild|podman build|podman run|run\.sh|start_test|test-", name)
        self.assertGreaterEqual(seen, 8)

    def test_the_build_images_are_there_before_the_build(self):
        for name in ("image.yml", "live-iso.yml"):
            body = (ROOT / ".github/workflows" / name).read_text()
            build = re.search(r"podman build .*--pull=(\w+)", body)
            self.assertEqual(build[1], "missing", name)
            self.assertLess(body.index("scripts/pull-bases.sh Containerfile"), build.start(), name)


if __name__ == "__main__":
    unittest.main()
