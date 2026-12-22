#!/usr/bin/env python3
"""nvidia/ci/require-private.sh with a fake skopeo and curl; no registry is contacted.

    python3 -I scripts/test-nvidia-require-private.py
"""
import os
import subprocess
import tempfile
import unittest
from pathlib import Path

SCRIPT = Path(__file__).resolve().parent.parent / "nvidia" / "ci" / "require-private.sh"


def run(exists=True, code="403", curl_fails=False, args=()):
    with tempfile.TemporaryDirectory() as tmp:
        d = Path(tmp)
        (d / "skopeo").write_text(f"#!/bin/sh\nexit {0 if exists else 1}\n")
        (d / "curl").write_text(f"#!/bin/sh\nprintf '%s' '{code}'\nexit {7 if curl_fails else 0}\n")
        for name in ("skopeo", "curl"):
            (d / name).chmod(0o755)
        return subprocess.run(["bash", str(SCRIPT), "nizho-os/nizho-nvidia", *args], capture_output=True, text=True,
                              env={"PATH": f"{d}:{os.environ['PATH']}"})


class RequirePrivateTest(unittest.TestCase):
    def test_an_existing_package_that_refuses_strangers_is_allowed(self):
        for code in ("401", "403"):
            self.assertEqual(run(code=code).returncode, 0, code)

    def test_public_is_refused(self):
        result = run(code="200")
        self.assertEqual(result.returncode, 1)
        self.assertIn("PUBLIC", result.stderr)

    def test_after_a_push_the_message_does_not_say_nothing_was_pushed(self):
        result = run(code="200", args=("after-push",))
        self.assertEqual(result.returncode, 1)
        self.assertIn("WAS pushed", result.stderr)
        self.assertNotIn("Nothing was pushed", result.stderr)
        self.assertIn("Nothing was pushed", run(code="200").stderr)

    def test_the_workflow_checks_before_and_after_the_push(self):
        workflow = (SCRIPT.parents[2] / ".github" / "workflows" / "nvidia.yml").read_text()
        call = 'sudo bash nvidia/ci/require-private.sh "${IMAGE#ghcr.io/}"'
        self.assertEqual(workflow.count(call), 4)
        self.assertEqual(workflow.count(call + " after-push\n"), 2)
        push = workflow.index("      - name: Push\n")
        sign = workflow.index("      - name: Sign, verify and publish\n")
        first, second = (i for i in range(len(workflow)) if workflow.startswith(call + " after-push\n", i))
        self.assertLess(workflow.index(call), push, "checked before the push")
        self.assertTrue(push < first < sign < second, "checked after the push, and again after signing")
        self.assertNotIn("org.opencontainers.image.source", workflow)

    def workflow(self):
        text = (SCRIPT.parents[2] / ".github" / "workflows" / "nvidia.yml").read_text()
        return text, "\n".join(line for line in text.splitlines() if not line.lstrip().startswith("#"))

    def test_test_branches_get_the_test_module_key_and_main_the_release_one(self):
        text, code = self.workflow()
        self.assertIn("      MODULE_KEY: ${{ github.ref == 'refs/heads/main' && 'release' || 'test' }}\n", code)
        gate = 'bash nvidia/ci/check-module-key.sh "$MODULE_KEY"'
        self.assertIn(gate, code)
        # The key is checked on the runner before it is written anywhere or given to a build.
        order = [code.index(gate), code.index("Resolve and verify the base image"), code.index('printf \'%s\\n\' "$MODSIGN_KEY" > "$keyfile"'),
                 code.index("sudo podman build")]
        self.assertEqual(order, sorted(order))
        self.assertIn('--build-arg MODULE_KEY="$MODULE_KEY"', code)
        for label in ('--label "org.nizho.module-key=$MODULE_KEY"', '--label "org.nizho.module-cert-sha256=$MODULE_CERT_SHA"'):
            self.assertIn(label, code)
        # A release is never published from a test build, and a test image says that it is one.
        self.assertIn('[ "$WHAT" = candidate ] || [ "$MODULE_KEY" = release ] ||', code)
        self.assertIn("TEST BUILD of Nizho", code)
        self.assertIn("signed with a TEST key, not the release key", code)
        self.assertIn("A release build contains the test module certificate.", code)
        self.assertNotIn("it is the real one in both", text)
        self.assertNotIn("so no run gets a key before a person has approved it", " ".join(text.split()))
        self.assertIn("Each must be set up with a required reviewer and without administrator bypass", " ".join(
            line.lstrip("# ") for line in text.splitlines()))

    def on_branch(self, ref, sha, head, status="behind", gh_ok=True):
        """Run the workflow's own "Refuse a commit that is not on this branch" block with a fake gh."""
        text, _ = self.workflow()
        start = text.index("        run: |\n", text.index("- name: Refuse a commit that is not on this branch"))
        block = text[start + len("        run: |\n"):text.index("      - name: Wait for the Image workflow")]
        script = "\n".join(line[10:] for line in block.splitlines())
        with tempfile.TemporaryDirectory() as tmp:
            d = Path(tmp)
            (d / "gh").write_text('#!/bin/bash\necho "$2" >> "$T/log"\n[ "$GH_OK" = 1 ] || exit 1\n'
                                  'case "$2" in */git/ref/*) echo "$HEAD" ;; *) echo "$STATUS" ;; esac\n')
            (d / "gh").chmod(0o755)
            env = {"PATH": f"{d}:{os.environ['PATH']}", "T": str(d), "GITHUB_REF": ref, "SHA": sha, "HEAD": head,
                   "STATUS": status, "GH_OK": "1" if gh_ok else "0", "GITHUB_REPOSITORY": "nizho-os/nizho",
                   "GITHUB_STEP_SUMMARY": str(d / "summary")}
            result = subprocess.run(["bash", "-c", script], env=env, capture_output=True, text=True)
            log = (d / "log").read_text() if (d / "log").exists() else ""
            return result, log

    def test_the_commit_must_be_on_main_or_on_the_test_branch_before_any_key(self):
        a, b = "a" * 40, "b" * 40
        # The head of main, or an earlier commit of main (an old Image run started again).
        result, log = self.on_branch("refs/heads/main", a, a)
        self.assertEqual(result.returncode, 0, result.stdout)
        self.assertIn(f"Building commit {a}, which is on the branch main. Read that commit", result.stdout)
        self.assertEqual(log.split(), ["repos/nizho-os/nizho/git/ref/heads/main"], "the branch, never a tag of that name")
        result, log = self.on_branch("refs/heads/main", b, a, "behind")
        self.assertEqual(result.returncode, 0)
        self.assertIn(f"repos/nizho-os/nizho/compare/{a}...{b}", log)
        # A tag named main at someone's own commit: workflow_run reports main, the commit is not on it.
        for status in ("ahead", "diverged", "identical", ""):
            result, _ = self.on_branch("refs/heads/main", b, a, status)
            self.assertEqual(result.returncode, 1, status)
            self.assertIn("is not on the branch main", result.stdout)
            self.assertIn("Nothing was built.", result.stdout)
        # The same on a test branch, with its own name.
        result, log = self.on_branch("refs/heads/test/nvidia-image", a, a)
        self.assertEqual(result.returncode, 0)
        self.assertIn("git/ref/heads/test/nvidia-image", log)
        self.assertEqual(self.on_branch("refs/heads/test/x", b, a, "ahead")[0].returncode, 1)
        # A tag, another branch, no answer, a short id.
        for ref in ("refs/tags/main", "refs/tags/test/x", "refs/heads/feature", "refs/pull/1/merge"):
            self.assertEqual(self.on_branch(ref, a, a)[0].returncode, 1, ref)
        self.assertEqual(self.on_branch("refs/heads/main", a, a, gh_ok=False)[0].returncode, 1)
        self.assertEqual(self.on_branch("refs/heads/main", a[:7], a)[0].returncode, 1)
        # It runs in the job without an environment, as its first step.
        text, code = self.workflow()
        first = code.index("- name: Refuse a commit that is not on this branch")
        self.assertLess(first, code.index("- name: Wait for the Image workflow"))
        self.assertLess(first, code.index("    environment:"))
        self.assertNotIn("secrets.", code[:code.index("\n  build:\n")])

    def test_main_does_not_start_while_the_image_is_not_published(self):
        text, _ = self.workflow()
        condition = " ".join(text[text.index("  wait-for-base:\n"):text.index("    runs-on:")].split())
        self.assertIn("((github.ref == 'refs/heads/main' && vars.NVIDIA_PUBLISH == 'yes') || "
                      "startsWith(github.ref, 'refs/heads/test/')) &&", condition)
        self.assertNotIn("(github.ref == 'refs/heads/main' ||", condition)

    def test_the_base_must_be_this_commit_and_latest_never_moves_back(self):
        _, code = self.workflow()
        base = 'sudo bash nvidia/ci/check-revision.sh base "$BASE_REPO@$digest" "$SHA"'
        newer = 'bash nvidia/ci/check-revision.sh newer "$IMAGE" "$SHA"'
        order = [code.index('cosign verify --key "$verify_key" "$BASE_REPO@$digest"'), code.index(base),
                 code.index(newer), code.index('echo "digest=$digest" >> "$GITHUB_OUTPUT"'), code.index("sudo podman build")]
        self.assertEqual(order, sorted(order), "after the signature check, before the digest is used")
        self.assertIn('if [ "$MODULE_KEY" = release ]; then\n            sudo --preserve-env=GH_TOKEN,GITHUB_REPOSITORY ' + newer, code)
        # The pushed image keeps the labels the next run and `nizho gpu on` read.
        self.assertIn('[ "$labels" = "$SHA $MODULE_KEY $MODULE_CERT_SHA" ] ||', code)
        self.assertLess(code.index('[ "$labels" = "$SHA $MODULE_KEY $MODULE_CERT_SHA" ] ||'), code.index("sudo skopeo copy --preserve-digests --digestfile"))

    def test_the_module_key_is_only_in_environments_with_a_reviewer(self):
        workflow = (SCRIPT.parents[2] / ".github" / "workflows" / "nvidia.yml").read_text()
        code = "\n".join(line for line in workflow.splitlines() if not line.lstrip().startswith("#"))
        self.assertEqual([line.strip() for line in code.splitlines() if "environment:" in line],
                         ["environment: ${{ github.ref == 'refs/heads/main' && 'nvidia-release' || 'nvidia-candidate' }}"])
        # The key is named only inside the job that has that environment.
        build = code.index("\n  build:\n")
        self.assertGreater(code.index("secrets.MODSIGN_KEY"), build)
        self.assertNotIn("vars.MODSIGN", code)
        self.assertNotIn("secrets.", code[:build])
        self.assertNotIn("Signing keys work as in image.yml", workflow)
        for path in ("keys/README.md", "docs/NVIDIA-GPU.md"):
            text = " ".join((SCRIPT.parents[2] / path).read_text().split())
            self.assertIn("`nvidia-candidate`", text, path)
            self.assertIn("`nvidia-release`", text, path)
            self.assertNotIn("`MODSIGN_KEY` of the `candidate` and `release` environments", text, path)
            self.assertNotIn("--env candidate", text, path)

    def test_a_run_started_by_a_fork_or_a_pull_request_never_builds(self):
        workflow = (SCRIPT.parents[2] / ".github" / "workflows" / "nvidia.yml").read_text()
        condition = " ".join(workflow[workflow.index("  wait-for-base:\n"):workflow.index("    runs-on:")].split())
        for part in ("github.event.workflow_run.conclusion == 'success'",
                     "github.event.workflow_run.event != 'pull_request'",
                     "github.event.workflow_run.head_repository.full_name == github.repository"):
            self.assertIn(part + " &&" if "full_name" not in part else part, condition)
        self.assertIn("    needs: wait-for-base\n", workflow)
        # The Image run that is waited for is one that publishes, never a pull request's.
        self.assertIn("runs?head_sha=$SHA&event=$event&per_page=1", workflow)
        self.assertIn('events=push\n', workflow)
        self.assertNotIn("pull_request", workflow[workflow.index("events=push"):workflow.index("Waiting for Image run")]
                         .replace("A pull request run", ""))

    def test_the_tool_that_runs_privileged_is_pinned(self):
        workflow = (SCRIPT.parents[2] / ".github" / "workflows" / "nvidia.yml").read_text()
        self.assertNotIn("fedora-bootc:", workflow)
        self.assertIn('"$BASE_REPO@$DIGEST_BASE" \\\n              rpm-ostree compose build-chunked-oci', workflow)

    def test_missing_is_refused(self):
        self.assertEqual(run(exists=False).returncode, 1)

    def test_no_clear_answer_is_refused(self):
        for kwargs in ({"code": "000", "curl_fails": True}, {"code": "429"}, {"code": "500"}, {"code": "404"},
                       {"code": ""}):
            self.assertEqual(run(**kwargs).returncode, 1, kwargs)


if __name__ == "__main__":
    unittest.main()
