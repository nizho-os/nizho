#!/usr/bin/env python3
"""scripts/release/left_out.py against a made-up GitHub, offline: one issue for a part, brought up to date, closed again."""
import json
import os
import re
import subprocess
import tempfile
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
SCRIPT = ROOT / "scripts/release/left_out.py"
WORKFLOW = (ROOT / ".github/workflows/image.yml").read_text()
# gh api -X METHOD repos/nizho-os/nizho/PATH [--input -], with its world in a file.
GH = r'''#!/usr/bin/env python3
import json, os, re, sys
p = os.environ["WORLD"]; w = json.load(open(p))
method, path = sys.argv[3], sys.argv[4].removeprefix("repos/nizho-os/nizho/")
data = json.load(sys.stdin) if "--input" in sys.argv else None
out = None
if method != "GET": w["log"].append([method, path])
if path.startswith("labels"):
    if method == "POST": w["labels"].append(data["name"]); out = {}
    else: out = [{"name": n} for n in w["labels"]]
elif path.startswith("issues?"):
    label = re.search("labels=([^&]*)", path).group(1)
    out = [i for i in w["issues"] if i["state"] == "open" and label in [l["name"] for l in i["labels"]]]
elif path == "issues":
    out = {"number": len(w["issues"]) + 1, "state": "open", "title": data["title"], "body": data["body"],
           "labels": [{"name": n} for n in data["labels"]], "user": {"login": "github-actions[bot]"}}
    w["issues"].append(out)
elif m := re.fullmatch(r"issues/(\d+)", path): w["issues"][int(m[1]) - 1].update(data)
elif re.fullmatch(r"issues/\d+/comments", path): w["comments"].append(data["body"])
else: sys.exit("not known: " + path)
json.dump(w, open(p, "w")); print(json.dumps(out))
'''


class LeftOut(unittest.TestCase):
    def setUp(self):
        self.dir = Path(self.enterContext(tempfile.TemporaryDirectory(prefix="nizho-issues-")))
        (self.dir / "gh").write_text(GH)
        (self.dir / "gh").chmod(0o755)
        self.world = self.dir / "world.json"
        self.world.write_text(json.dumps({"labels": [], "issues": [], "comments": [], "log": []}))

    def go(self, *args, **more):
        env = {"PATH": f"{self.dir}:/usr/bin:/bin", "WORLD": str(self.world), "GITHUB_REPOSITORY": "nizho-os/nizho", "GITHUB_REF": "refs/heads/main",
               "GITHUB_OUTPUT": str(self.dir / "out"), "GITHUB_STEP_SUMMARY": str(self.dir / "summary"), "GITHUB_RUN_ID": "987", "NIZHO_RELEASE_WAIT": "0", **more}
        done = subprocess.run(["python3", "-I", str(SCRIPT), *args], env=env, capture_output=True, text=True, timeout=30)
        self.said = done.stdout + done.stderr
        return done.returncode

    def issues(self, run, *parts, code=0, **more):
        self.assertEqual(self.go("issues", LEFT_OUT=json.dumps(parts), GITHUB_RUN_NUMBER=str(run), **more), code, self.said)
        return json.loads(self.world.read_text())

    def test_one_issue_for_a_part_and_none_twice(self):
        world = self.issues(10, ["dock", "error: Hunk #2 FAILED"], ["wheel", "main.cpp:3: error"])
        self.assertEqual([i["title"] for i in world["issues"]], ["Left out of the image: Nizho's changes to the Classic dock", "Left out of the image: The format wheel and the edit wheel"])
        self.assertIn("`error: Hunk #2 FAILED`", world["issues"][0]["body"])
        self.assertIn("https://github.com/nizho-os/nizho/actions/runs/987", world["issues"][0]["body"])
        self.assertEqual([l["name"] for l in world["issues"][0]["labels"]], ["left-out"])
        world = self.issues(11, ["dock", "another reason"], ["wheel", "main.cpp:3: error"])
        self.assertEqual((len(world["issues"]), world["comments"]), (2, []), "nobody is told twice")
        self.assertIn("another reason", world["issues"][0]["body"])
        self.assertIn("run 11 ", world["issues"][0]["body"])

    def test_the_issue_closes_when_the_part_is_back(self):
        self.issues(10, ["dock", "x"], ["wheel", "x"])
        world = self.issues(12, ["wheel", "x"])
        self.assertEqual([i["state"] for i in world["issues"]], ["closed", "open"])
        self.assertEqual(len(world["comments"]), 1)
        world = self.issues(13, ["dock", "x"], ["wheel", "x"])
        self.assertEqual([i["state"] for i in world["issues"]], ["closed", "open", "open"], "a new time, a new issue")

    def test_an_older_run_that_ends_late_changes_nothing(self):
        before = self.issues(20, ["dock", "new"])["issues"]
        self.assertEqual(self.issues(19)["issues"], before)
        self.assertEqual(self.issues(19, ["dock", "old"])["issues"], before)

    def test_issues_of_other_people_are_left_alone(self):
        world = json.loads(self.world.read_text())
        world["issues"] = [{"number": 1, "state": "open", "title": "x", "body": "<!-- left-out dock run 1 -->", "labels": [{"name": "left-out"}], "user": {"login": "someone"}},
                           {"number": 2, "state": "open", "title": "x", "body": None, "labels": [{"name": "left-out"}], "user": {"login": "github-actions[bot]"}}]
        self.world.write_text(json.dumps(world))
        self.assertEqual(self.issues(5)["issues"], world["issues"])

    def test_only_on_main(self):
        for more in ({"GITHUB_REF": "refs/heads/test/x"}, {"GITHUB_REPOSITORY": "someone/nizho"}):
            self.assertEqual(self.issues(5, ["dock", "x"], code=1, **more)["log"], [])

    def test_the_summary_and_the_output(self):
        for text, parts in (("", []), ("wheel\tx\ty\terror: `rm -rf` ::set-env:: | @someone\x1b[31m\n", [["wheel", "error: 'rm -rf' : :set-env: : | @someone[31m"]])):
            with self.subTest(text=text):
                (self.dir / "out").unlink(missing_ok=True)
                (self.dir / "list").write_text(text)
                self.assertEqual(self.go("summary", str(self.dir / "list")), 0, self.said)
                self.assertEqual((self.dir / "out").read_text(), "left_out=" + json.dumps(parts) + "\n")
        self.assertIn("| The format wheel and the edit wheel (`wheel`) | `error: 'rm -rf'", (self.dir / "summary").read_text())
        for bad in ("nonsense\tx\ty\tz\n", "wheel\tx\n"):
            (self.dir / "list").write_text(bad)
            self.assertEqual(self.go("summary", str(self.dir / "list")), 1)

    def test_the_workflow(self):
        job = WORKFLOW.split("\n  left-out:\n")[1].split("\n  # Installs the version")[0]
        self.assertIn("github.ref == 'refs/heads/main'", job)
        self.assertEqual(re.findall(r"(?m)^      ([a-z-]+: (?:read|write))$", job), ["contents: read", "issues: write"])
        self.assertNotRegex(job, r"secrets\.|environment:")
        self.assertIn("left_out.py issues", job)
        self.assertNotIn("left-out", WORKFLOW.split("\n  publish:\n")[1], "an update does not wait for it")

    def test_parts_broken_on_purpose_never_take_the_place_of_a_good_image(self):
        push = WORKFLOW.split("      - name: Push candidate\n")[1].split("\n      - ")[0]
        self.assertIn("BREAK_PARTS: ${{ inputs.break_parts }}\n", push)
        script = re.sub(r"(?m)^ {10}", "", push.split("        run: |\n")[1])
        (self.dir / "sudo").write_text('#!/bin/sh\ncase "$*" in *login*) cat >/dev/null ;; esac\nfor last; do :; done\necho "$last" >> pushed\necho sha256:1 > digest\n')
        (self.dir / "sudo").chmod(0o755)
        for typed, tags in (("", ["candidate", "candidate-1234567"]), ("all", ["candidate-broken-1234567"]), ("dock wheel", ["candidate-broken-1234567"]), (" ", ["candidate-broken-1234567"])):
            with self.subTest(typed=typed):
                for name in ("pushed", "out"):
                    (self.dir / name).unlink(missing_ok=True)
                subprocess.run(["bash", "-e", "-o", "pipefail", "-c", script], cwd=self.dir, check=True, timeout=30, capture_output=True,
                               env={"PATH": f"{self.dir}:/usr/bin:/bin", "IMAGE": "ghcr.io/x/y", "TOKEN": "t", "ACTOR": "a", "BREAK_PARTS": typed,
                                    "GITHUB_SHA": "1234567890", "GITHUB_ENV": str(self.dir / "env"), "GITHUB_OUTPUT": str(self.dir / "out")})
                pushed = re.findall(r"docker://ghcr\.io/x/y:(\S+)", (self.dir / "pushed").read_text())
                self.assertEqual(pushed, tags)
                self.assertIn(f"tag={tags[-1]}\n", (self.dir / "out").read_text())
        # No other step or job of such a run gives the image away: main refuses it (test-build-context.py), and these say no as well.
        self.assertEqual(len(re.findall(r"docker://\$IMAGE:(?!\$tag\b)\S+", push)), 0)
        for name in ("Hand the image to the Live ISO workflow", "Keep the image for the Live ISO workflow"):
            self.assertRegex(WORKFLOW, rf"- name: {name}\n        if: .* && !inputs\.break_parts\n")
        for job in ("left-out", "publish"):
            self.assertRegex(WORKFLOW.split(f"\n  {job}:\n")[1].split("runs-on")[0], r"    if: [^|]*github\.ref == 'refs/heads/main' && !inputs\.break_parts && ")


if __name__ == "__main__":
    unittest.main()
