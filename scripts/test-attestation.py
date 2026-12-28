#!/usr/bin/env python3
"""Test the public build records (attestations) of the image and the installer ISO, offline.

    python3 -I scripts/test-attestation.py

One class reads the workflow files: which jobs make a record, for which bytes, with which rights, and that
nothing about updates depends on it. The other runs the workflow's own script steps with a stand-in for gh.
What this cannot show is that GitHub accepts the record; the job "attest" looks it up itself for that.
"""
import os
import re
import subprocess
import sys
import tempfile
import textwrap
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
WORKFLOWS = ROOT / ".github" / "workflows"
GOOD = "sha256:" + "a" * 64
OTHER = "sha256:" + "b" * 64


def workflow(name):
    return (WORKFLOWS / name).read_text(encoding="utf-8")


def job(body, name):
    """The text of one job, without comment lines."""
    m = re.search(rf"^  {re.escape(name)}:\n(.*?)(?=^  [a-z][a-z-]*:\n|^  #|\Z)", body, re.M | re.S)
    return "\n".join(l for l in m.group(1).splitlines() if not l.lstrip().startswith("#")) + "\n"


def script(body, step):
    """The script of the step with this name."""
    m = re.search(rf"- name: {re.escape(step)}\n(?:        .*\n)*?        run: \|\n((?:          .*\n|\n)+)", body)
    return textwrap.dedent(m.group(1))


def rights(body):
    m = re.search(r"^    permissions:\n((?:      .*\n)+)", body, re.M)
    return {l.split("#")[0].strip() for l in m.group(1).splitlines()}


def condition(body):
    return re.search(r"^    if: (.*)$", body, re.M).group(1)


class Workflows(unittest.TestCase):
    def test_the_image_record_is_for_the_image_that_was_built_and_started(self):
        body = job(workflow("image.yml"), "attest")
        self.assertIn("needs: [build, start-test]", body)
        self.assertIn("TESTED: ${{ needs.start-test.outputs.tested }}", body)
        self.assertIn("BUILT: ${{ needs.build.outputs.digest }}", body)
        self.assertIn("subject-digest: ${{ env.TESTED }}", body)
        self.assertIn("subject-name: ${{ env.IMAGE }}\n", body)
        self.assertLess(body.index("Take only the image"), body.index("actions/attest@"))
        self.assertEqual(condition(body), condition(job(workflow("image.yml"), "start-test")))

    def test_the_build_signs_before_the_digest_goes_on(self):
        # A failed signature ends the job "build", so neither the start test nor the record follows.
        body = job(workflow("image.yml"), "build")
        self.assertIn("cosign sign", body)
        self.assertNotIn("continue-on-error", body)

    def test_the_iso_record_is_only_for_an_iso_this_run_built(self):
        body = workflow("live-iso.yml")
        self.assertIn("sha256: ${{ steps.sum.outputs.sha256 }}", job(body, "iso"))
        self.assertRegex(body, r"id: sum\n        if: steps\.reuse\.outputs\.run == ''\n")
        attest = job(body, "attest")
        self.assertIn("needs: iso\n", attest)
        self.assertIn("needs.iso.outputs.sha256 != ''", condition(attest))
        self.assertIn("subject-digest: sha256:${{ needs.iso.outputs.sha256 }}", attest)
        self.assertIn("subject-name: nizho-live.iso\n", attest)

    def test_nothing_about_updates_waits_for_a_record(self):
        body = workflow("image.yml")
        self.assertIn("needs: [build, start-test]\n", job(body, "publish"))
        for path in sorted(WORKFLOWS.glob("*.yml")):
            for needs in re.findall(r"^    needs: (.*)$", path.read_text(encoding="utf-8"), re.M):
                self.assertNotIn("attest", needs, path.name)
        for path in ("scripts/release/release.py", "scripts/start-test/start_test.py", "system/nizho-update-trust"):
            self.assertNotIn("attestation", (ROOT / path).read_text(encoding="utf-8"), path)

    def test_a_failure_is_seen(self):
        for name in ("image.yml", "live-iso.yml"):
            self.assertNotRegex(job(workflow(name), "attest"), r"continue-on-error|always\(\)|cancelled\(\)|\|\| true", name)

    def test_the_rights_are_in_the_attest_jobs_only(self):
        for path in sorted(WORKFLOWS.glob("*.yml")):
            body = path.read_text(encoding="utf-8")
            made = len(re.findall(r"uses: actions/attest", body))
            if path.name != "pages.yml":  # GitHub Pages asks for this right too
                self.assertEqual(len(re.findall(r"^ *id-token: write", body, re.M)), made, path.name)
            self.assertEqual(len(re.findall(r"^ *attestations: write", body, re.M)), made, path.name)
        for name in ("image.yml", "live-iso.yml"):
            self.assertEqual(rights(job(workflow(name), "attest")), {"id-token: write", "attestations: write"}, name)

    def test_the_attest_jobs_hold_no_key_and_run_no_code_of_the_image(self):
        for name in ("image.yml", "live-iso.yml"):
            body = job(workflow(name), "attest")
            self.assertNotRegex(body, r"secrets\.|environment:|actions/checkout|podman|sudo", name)
            self.assertIn("github.repository == 'nizho-os/nizho'", condition(body), name)

    def test_the_registry_gets_nothing_new(self):
        for name in ("image.yml", "live-iso.yml"):
            self.assertNotIn("push-to-registry", workflow(name), name)

    def test_the_action_is_named_by_commit_and_is_the_same_twice(self):
        used = {u for n in ("image.yml", "live-iso.yml") for u in re.findall(r"uses: (actions/attest\S*)", workflow(n))}
        self.assertEqual(len(used), 1, used)
        self.assertRegex(used.pop(), r"^actions/attest@[0-9a-f]{40}$")

    def test_the_document_asks_for_our_workflows_and_the_main_branch(self):
        text = (ROOT / "docs/BUILD-ATTESTATION.md").read_text(encoding="utf-8")
        asked = re.findall(r"^    gh attestation verify(?:.*\\\n)*.*", text, re.M)
        self.assertEqual(len(asked), 2)
        for command, name in zip(asked, ("image.yml", "live-iso.yml")):
            self.assertIn(f"--signer-workflow nizho-os/nizho/.github/workflows/{name}", command)
            self.assertIn("--source-ref refs/heads/main", command)
            self.assertIn("--repo nizho-os/nizho", command)
            self.assertTrue((WORKFLOWS / name).is_file())
        image = re.search(r"^\s*IMAGE:\s*(\S+)", workflow("image.yml"), re.M).group(1)
        self.assertIn(f"oci://{image}:latest", asked[0])

    def test_this_check_runs_in_ci(self):
        self.assertIn("python3 -I scripts/test-attestation.py", workflow("checks.yml"))


class Steps(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.dir = Path(self.tmp.name)
        self.addCleanup(self.tmp.cleanup)

    def program(self, name, text):
        path = self.dir / name
        path.write_text("#!/bin/bash\n" + text)
        path.chmod(0o755)

    def run_script(self, text, **env):
        # GitHub runs a step with bash -e.
        return subprocess.run(["bash", "-e", "-c", text], capture_output=True, text=True,
                              env={"PATH": f"{self.dir}:{os.environ['PATH']}", "CALLS": str(self.dir / "calls"), **env})

    def test_only_the_built_and_started_image_goes_on(self):
        take = script(job(workflow("image.yml"), "attest"), "Take only the image that was built and started")
        self.assertEqual(self.run_script(take, BUILT=GOOD, TESTED=GOOD).returncode, 0)
        for built, tested in ((GOOD, OTHER), (GOOD, ""), ("", ""), ("latest", "latest"), (GOOD, GOOD + "\nx")):
            done = self.run_script(take, BUILT=built, TESTED=tested)
            self.assertEqual(done.returncode, 1, (built, tested))
            self.assertIn("::error::", done.stdout)

    def look_up(self, gh):
        self.program("gh", 'echo "$*" >> "$CALLS"\n' + gh)
        self.program("sleep", "")
        text = script(job(workflow("image.yml"), "attest"), "Look it up as anyone can")
        return self.run_script(text, IMAGE="ghcr.io/nizho-os/nizho", TESTED=GOOD, GITHUB_REPOSITORY="nizho-os/nizho",
                               GITHUB_REF="refs/heads/main", GITHUB_SHA="c" * 40,
                               GITHUB_STEP_SUMMARY=str(self.dir / "summary"))

    def test_the_record_is_looked_up_by_digest_workflow_branch_and_commit(self):
        self.assertEqual(self.look_up("exit 0").returncode, 0)
        call = (self.dir / "calls").read_text()
        for part in (f"attestation verify oci://ghcr.io/nizho-os/nizho@{GOOD}", "--repo nizho-os/nizho",
                     "--signer-workflow nizho-os/nizho/.github/workflows/image.yml",
                     "--source-ref refs/heads/main", "--source-digest " + "c" * 40):
            self.assertIn(part, call)
        self.assertIn(GOOD, (self.dir / "summary").read_text())

    def test_a_late_record_is_waited_for(self):
        self.assertEqual(self.look_up('[ "$(wc -l < "$CALLS")" -ge 3 ]').returncode, 0)

    def test_a_missing_record_makes_the_job_red(self):
        done = self.look_up("exit 1")
        self.assertEqual(done.returncode, 1)
        self.assertIn("::error::", done.stdout)
        self.assertEqual(len((self.dir / "calls").read_text().splitlines()), 3)

    def test_the_iso_sum_is_read_from_the_file_beside_it(self):
        text = script(workflow("live-iso.yml"), "Note its SHA-256").replace("/mnt/out", str(self.dir))
        for line, ok in (("d" * 64 + "  nizho-live.iso\n", True), ("", False), ("not a sum\n", False)):
            (self.dir / "nizho-live.iso.sha256").write_text(line)
            out = self.dir / "output"
            out.write_text("")
            done = self.run_script(text, GITHUB_OUTPUT=str(out))
            self.assertEqual(done.returncode == 0, ok, line)
            self.assertEqual(out.read_text(), "sha256=" + "d" * 64 + "\n" if ok else "")


if __name__ == "__main__":
    sys.exit(unittest.main(verbosity=1))
