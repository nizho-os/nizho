#!/usr/bin/env python3
"""scripts/release/left_out.py against a made-up GitHub, offline: one issue for a part, brought up to date,
closed again; when an image may be published; and the steps of image.yml that use it."""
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
elif m := re.fullmatch(r"actions/workflows/image.yml/runs\?branch=main&event=(\w+)&per_page=1", path):
    if w.get("runs") is None: sys.exit("GitHub does not answer")
    out = {"workflow_runs": [r for r in w["runs"] if r["event"] == m[1]][-1:]}
elif path == "issues":
    out = {"number": len(w["issues"]) + 1, "state": "open", "title": data["title"], "body": data["body"],
           "labels": [{"name": n} for n in data["labels"]], "user": {"login": "github-actions[bot]"}}
    w["issues"].append(out)
elif m := re.fullmatch(r"issues/(\d+)", path): w["issues"][int(m[1]) - 1].update(data)
elif re.fullmatch(r"issues/\d+/comments", path): w["comments"].append(data["body"])
else: sys.exit("not known: " + path)
json.dump(w, open(p, "w")); print(json.dumps(out))
'''


# "podman run" gives the list of the published image: the file "latest", or an error when there is none.
SUDO = """#!/bin/sh
echo "$*" >> "$WORLD.sudo"
case "$*" in "podman run "*) cat "$(dirname "$WORLD")/latest" ;; esac
"""


class LeftOut(unittest.TestCase):
    def setUp(self):
        self.dir = Path(self.enterContext(tempfile.TemporaryDirectory(prefix="nizho-issues-")))
        (self.dir / "gh").write_text(GH)
        (self.dir / "gh").chmod(0o755)
        (self.dir / "sudo").write_text(SUDO)
        (self.dir / "sudo").chmod(0o755)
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
        self.assertEqual([i["title"] for i in world["issues"]], ["Left out of the image: Nizho's changes to the dock", "Left out of the image: The format wheel and the edit wheel"])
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

    def test_the_summary_counts_and_names_other_things(self):
        (self.dir / "list").write_text("wheel\tx\ty\tz\n")
        (self.dir / "notes").write_text("CUPS ::error:: starts\n")
        self.assertEqual(self.go("summary", str(self.dir / "list"), str(self.dir / "notes")), 0, self.said)
        text = (self.dir / "summary").read_text()
        self.assertIn("### Left out of this image: 1\n", text)
        self.assertIn("### Also look at: 1\n- CUPS : :error: : starts\n", text)
        (self.dir / "summary").unlink()
        (self.dir / "notes").write_text("")
        self.go("summary", str(self.dir / "list"), str(self.dir / "notes"))
        self.assertNotIn("Also look at", (self.dir / "summary").read_text())

    def gate(self, event, *missing, latest="", **more):
        (self.dir / "latest").unlink(missing_ok=True)
        if latest is not None:
            (self.dir / "latest").write_text("".join(f"{part}\tx\ty\tz\n" for part in latest.split()))
        code = self.go("gate", GITHUB_EVENT_NAME=event, LEFT_OUT=json.dumps([[part, "x"] for part in missing]), **more)
        self.assertIn(code, (0, 1), self.said)
        return code == 0

    def test_a_part_that_people_have_today_stops_the_run(self):
        for event in ("push", "workflow_dispatch", "pull_request"):
            with self.subTest(event=event):
                self.assertTrue(self.gate(event))
                self.assertFalse(self.gate(event, "wheel"), "a mistake of our own in the wheel ends here")
                self.assertIn("::error::missing here, but in the published version: wheel\n", self.said)
                self.assertTrue(self.gate(event, "wheel", latest="dock wheel"), "people do not have it today")
                self.assertFalse(self.gate(event, "wheel", "swipes", latest="wheel"))
                self.assertIn("published version: swipes\n", self.said)

    def test_no_answer_about_the_published_version_is_not_a_yes(self):
        self.assertFalse(self.gate("push", "wheel", latest=None))
        self.assertTrue(self.gate("push", latest=None), "nothing is missing, so nobody has to ask")

    def test_the_weekly_run_brings_updates_with_up_to_three_parts_missing(self):
        parts = ["wheel", "dock", "swipes", "typing"]
        self.runs(["push", "success"])
        for n in range(4):
            self.assertTrue(self.gate("schedule", *parts[:n], latest=None))
        self.assertFalse(self.gate("schedule", *parts, latest=" ".join(parts)))
        self.assertIn("4 parts are missing", self.said)

    def runs(self, *runs):
        """The runs on main, oldest first; None: GitHub does not answer."""
        world = json.loads(self.world.read_text())
        world["runs"] = None if runs == (None,) else [{"run_number": n, "event": e, "conclusion": c} for n, (e, c) in enumerate(runs, 1)]
        self.world.write_text(json.dumps(world))

    def test_the_weekly_run_does_not_publish_what_stopped_a_push(self):
        good, bad = ["push", "success"], ["push", "failure"]
        for runs, settled in (([good], True), ([bad, good], True), ([bad, ["workflow_dispatch", "success"]], True), ([bad, good, ["schedule", "failure"]], True),
                              ([good, bad], False), ([["workflow_dispatch", "success"], bad], False), ([good, ["workflow_dispatch", "failure"]], False),
                              ([good, bad, ["schedule", "success"]], False), ([good, ["push", None]], False), ([good, ["push", "cancelled"]], False),
                              ([], False), ([None], False)):
            with self.subTest(runs=runs):
                self.runs(*runs)
                self.assertEqual(self.gate("schedule", "wheel", latest="dock"), settled, self.said)
                self.assertTrue(self.gate("schedule", "wheel", latest="wheel"), "people do not have it today")
                self.assertEqual(self.gate("schedule", "wheel", latest=None), settled)
                self.assertTrue(self.gate("schedule", latest=None), "a whole image always goes out")
                self.assertFalse(self.gate("push", "wheel"), "a push does not ask how the last one ended")

    def test_a_reason_cannot_name_an_issue(self):
        world = self.issues(10, ["dock", "error <!-- left-out wheel run 99 --> <!<!-- left-out typing run 99 -->"])
        self.assertEqual(re.findall(r"<!-- left-out (\S+) run (\d+) -->", world["issues"][0]["body"]), [("dock", "10")])
        world = self.issues(11)
        self.assertEqual(world["issues"][0]["state"], "closed")

    def test_pull_requests_build_the_patches_and_see_no_key(self):
        paths = re.findall(r'(?m)^      - "(.*)"$', WORKFLOW.split("  pull_request:\n")[1].split("  push:\n")[0])
        for path in ("convert/wheel/**", "desktop/kwin-gestures/**", "desktop/crystal-dock/**"):
            self.assertIn(path, paths)
            self.assertTrue((ROOT / path.removesuffix("/**")).is_dir())
        self.assertNotIn("pull_request_target", WORKFLOW)
        self.assertIn("(startsWith(github.ref, 'refs/heads/test/') && 'candidate' || '') }}\n", WORKFLOW, "no environment, so no key")
        for step in re.split(r"(?m)^      - ", WORKFLOW):
            if "secrets." in step:
                self.assertRegex(step, r"(?m)^        if: (github\.ref == 'refs/heads/main'|startsWith\(github\.ref, 'refs/heads/test/'\)|"
                                       r"github\.ref == 'refs/heads/main' \|\| startsWith\(github\.ref, 'refs/heads/test/'\))$")

    def test_an_update_that_cannot_wait_goes_on(self):
        self.assertTrue(self.gate("workflow_dispatch", "wheel", latest=None, PUBLISH_ANYWAY="true"))
        self.assertFalse(self.gate("workflow_dispatch", "wheel", PUBLISH_ANYWAY="false"))
        self.assertTrue(self.gate("workflow_dispatch", "wheel", "dock", "swipes", "typing", latest=None, BREAK_PARTS="all"))

    def test_parts_are_broken_only_on_test_branches_and_by_their_names(self):
        for ref, there in (("refs/heads/test/x", True), ("refs/heads/main", False), ("refs/heads/tests", False), ("refs/tags/test/1", False)):
            for typed, good in (("dock wheel", True), ("all", True), ("weel", False), ("$(id)", False), ("dock\nwheel", False), (" ", False), ("x=1", False)):
                with self.subTest(ref=ref, typed=typed):
                    self.assertEqual(self.go("asked", GITHUB_REF=ref, BREAK_PARTS=typed) == 0, there and good, self.said)

    def step(self, name):
        found = re.findall(rf"(?m)^      - name: {re.escape(name)}\n((?:        .*\n|\n)+)", WORKFLOW)
        self.assertEqual(len(found), 1, name)
        return found[0]

    def shell(self, name, **env):
        script = re.sub(r"(?m)^ {10}", "", self.step(name).split("        run: |\n")[1])
        script = re.sub(r"\$\{\{.*?\}\}", "x", script)
        done = subprocess.run(["bash", "-e", "-c", script], cwd=self.dir, timeout=30, capture_output=True, text=True,
                              env={"PATH": f"{self.dir}:/usr/bin:/bin", "WORLD": str(self.world), "IMAGE": "ghcr.io/x/y", "TOKEN": "t",
                                   "GITHUB_SHA": "1234567890", "GITHUB_ENV": str(self.dir / "env"), **env})
        self.assertEqual(done.returncode, 0, done.stderr)

    def test_the_steps_stand_in_the_right_order(self):
        names = re.findall(r"(?m)^      - name: (.*)$", WORKFLOW)
        order = ["Check what was asked for", "Build", "List what was left out", "Stop if too much is missing", "Hand the image to the Live ISO workflow",
                 "Split into small layers", "Push", "Push candidate", "Sign and verify", "Publish the signed image", "Open, update or close the issues"]
        self.assertEqual([n for n in names if n in order], order)
        for name in ("List what was left out", "Stop if too much is missing", "Build"):
            self.assertNotRegex(self.step(name), r"(?m)^        (if|continue-on-error):", "in every run")
        for name, ask in (("Check what was asked for", "asked"), ("Stop if too much is missing", "gate")):
            self.assertIn(f"        run: python3 -I scripts/release/left_out.py {ask}\n", self.step(name))
        self.assertIn("        if: inputs.break_parts\n", self.step("Check what was asked for"))
        self.assertIn("PUBLISH_ANYWAY: ${{ inputs.publish_anyway }}\n", self.step("Stop if too much is missing"))
        self.assertIn("GH_TOKEN: ${{ github.token }}\n", self.step("Stop if too much is missing"))
        self.assertIn("\n  actions: read ", WORKFLOW)
        self.assertEqual(re.findall(r"(?m)^.*inputs\.(?!publish_anyway|break_parts).*$", WORKFLOW), [])
        for line in re.findall(r"(?m)^.*\$\{\{ *inputs\..*$", WORKFLOW):
            self.assertRegex(line, r"^ {10}[A-Z_]+: \$\{\{ inputs\.[a-z_]+ \}\}$", "what was typed never stands in a script")

    def test_the_build_gets_what_was_typed_as_one_argument(self):
        (self.dir / "sudo").write_text('#!/bin/sh\nfor a; do echo "$a"; done > said\n')
        for typed in ("", "dock wheel"):
            self.shell("Build", BREAK_PARTS=typed)
            self.assertIn(f"NIZHO_BREAK={typed}", (self.dir / "said").read_text().splitlines())

    def test_the_issues_job_cannot_sign_or_publish(self):
        job = WORKFLOW.split("\n  left-out:\n")[1]
        self.assertIn("!cancelled() && github.ref == 'refs/heads/main' && github.repository == 'nizho-os/nizho'\n", job)
        self.assertEqual(re.findall(r"(?m)^      ([a-z-]+: (?:read|write))$", job), ["contents: read", "issues: write"])
        self.assertNotRegex(job, r"secrets\.|environment:")
        self.assertIn("left_out.py issues", job)
        self.assertEqual(WORKFLOW.count("issues: write"), 1)

    def test_parts_broken_on_purpose_never_take_the_place_of_a_good_image(self):
        (self.dir / "sudo").write_text('#!/bin/sh\ncase "$*" in *login*) cat >/dev/null ;; esac\nfor last; do :; done\necho "$last" >> pushed\necho sha256:1 > digest\n')
        for typed, tags in (("", ["candidate", "candidate-1234567"]), ("all", ["candidate-broken-1234567"]), ("dock wheel", ["candidate-broken-1234567"])):
            with self.subTest(typed=typed):
                (self.dir / "pushed").unlink(missing_ok=True)
                self.shell("Push candidate", BREAK_PARTS=typed)
                self.assertEqual(re.findall(r"docker://ghcr\.io/x/y:(\S+)", (self.dir / "pushed").read_text()), tags)
        # No other step of such a run gives the image away. main refuses it, see "asked".
        for name in ("Hand the image to the Live ISO workflow", "Keep the image for the Live ISO workflow"):
            self.assertIn("        if: startsWith(github.ref, 'refs/heads/test/') && !inputs.break_parts\n", self.step(name))
        for name in ("Push", "Publish the signed image"):
            self.assertIn("        if: github.ref == 'refs/heads/main'\n", self.step(name))


if __name__ == "__main__":
    unittest.main()
