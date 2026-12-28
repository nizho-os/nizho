#!/usr/bin/env python3
"""The parts of Nizho an image came without (docs/LEFT-OUT-PARTS.md): on the run's page, as issues, and when to stop.

    left_out.py asked          is what a person typed into "Run workflow" allowed on this branch?
    left_out.py summary FILE [NOTES]
                               write the image's list to the run's summary, and to the output "left_out". Each line of
                               NOTES is something else to look at
    left_out.py gate           may this image be published? See decide()
    left_out.py issues         on main: one issue for each part in $LEFT_OUT, closed when the part is back

Called by image.yml. FILE is /usr/share/nizho/left-out.tsv from the image. The last field of a line comes from a
compiler or from dnf, so it is text nobody checked: it goes through files and variables only, never into a shell line,
and stands in the issue as one line of code. An issue that is open already gets the new text, so nobody is told twice.
Whatever cannot be found out is an error, never a yes. The tests are in scripts/test-left-out-issues.py.
Exit codes: 0 done; 1 an error, or the image may not be published; 2 wrong arguments.
"""
import json
import os
import re
import subprocess
import sys
import time
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent.parent
REPOSITORY = "nizho-os/nizho"
LATEST = "ghcr.io/nizho-os/nizho:latest"
BOT = "github-actions[bot]"
LABEL = "left-out"
MARK = re.compile(r"<!-- left-out ([a-z-]+) run ([0-9]+) -->")
# Nobody looks at the weekly run. With more parts missing than this, something bigger is wrong than one part.
MOST_IN_A_WEEKLY_RUN = 3


class Stop(Exception):
    """Something is wrong or cannot be found out."""


def env(name):
    value = os.environ.get(name, "")
    if not value:
        raise Stop(f"{name} is not set")
    return value


def tell(text):
    print(text)
    path = os.environ.get("GITHUB_STEP_SUMMARY")
    if path:
        with open(path, "a") as f:
            f.write(text + "\n\n")


def tool(*argv, data=None, tries=3):
    """Run a program without a shell. Read-only calls are tried again, a server can have a bad minute."""
    for left in range(tries - 1, -1, -1):
        try:
            done = subprocess.run(argv, input=data, capture_output=True, timeout=1800)
        except (OSError, subprocess.TimeoutExpired) as e:
            raise Stop(f"{argv[0]}: {e.__class__.__name__}") from e
        if done.returncode == 0:
            return done.stdout
        if left:
            time.sleep(float(os.environ.get("NIZHO_RELEASE_WAIT", "15")))
    raise Stop(f"{' '.join(argv[:3])} failed: {done.stderr.decode(errors='replace').strip()[-400:]}")


def api(path, method="GET", fields=None, tries=3):
    argv = ["gh", "api", "-X", method, f"repos/{REPOSITORY}/{path}"]
    if fields is None:
        return json.loads(tool(*argv, tries=tries) or b"null")
    return json.loads(tool(*argv, "--input", "-", data=json.dumps(fields).encode(), tries=tries) or b"null")


def known():
    rows = [l.split("\t") for l in (ROOT / "system/build/parts.tsv").read_text().splitlines() if l and not l.startswith("#")]
    return {row[0]: row[1:] for row in rows}


def plain(text):
    """One line that can stand between two backticks, cannot begin a workflow command and cannot hold a MARK."""
    text = "".join(c for c in text if c.isprintable()).replace("`", "'").replace("::", ": :").replace("<!--", "<! --")
    return " ".join(text.split())[:300] or "no reason was given"


def read_list(text):
    """[[id, reason]] of an image's list. Names and explanations come from our own file, not from the image."""
    parts = []
    for line in text.splitlines():
        fields = line.split("\t")
        if len(fields) != 4 or fields[0] not in known():
            raise Stop("the image's list of missing parts cannot be read")
        parts.append([fields[0], plain(fields[3])])
    return parts


# ---- before the build -------------------------------------------------------------------------

def asked():
    """Parts are broken on purpose only on test branches, and a wrong name would break nothing without a word."""
    typed = os.environ.get("BREAK_PARTS", "")
    if not typed:
        return
    if not env("GITHUB_REF").startswith("refs/heads/test/"):
        raise Stop("parts are broken on purpose only on test/** branches")
    if not re.fullmatch(r"[a-z-]+( [a-z-]+)*", typed) or not all(p == "all" or p in known() for p in typed.split(" ")):
        raise Stop("break_parts takes ids from system/build/parts.tsv with one space between them, or all")
    tell("**Broken on purpose for a test:** `" + typed + "`. This image only gets a tag that begins with candidate-broken.")


# ---- after the build --------------------------------------------------------------------------

def summary(file, notes=None):
    parts = read_list(Path(file).read_text(errors="replace"))
    names = known()
    if parts:
        tell(f"### Left out of this image: {len(parts)}\nA step for these failed. The image has KDE's or Fedora's own part "
             "instead, if there is one (docs/LEFT-OUT-PARTS.md).\n\n| Part | Why |\n|---|---|\n"
             + "\n".join(f"| {names[i][0]} (`{i}`) | `{why.replace('|', '/')}` |" for i, why in parts))
    else:
        tell("Nothing was left out of this image.")
    more = [plain(l) for l in Path(notes).read_text(errors="replace").splitlines() if l.strip()] if notes else []
    if more:
        tell(f"### Also look at: {len(more)}\n" + "\n".join(f"- {line}" for line in more))
    with open(env("GITHUB_OUTPUT"), "a") as f:
        f.write("left_out=" + json.dumps(parts) + "\n")


def missing_from_latest():
    """The ids the published image came without. One from before this list existed has every part."""
    text = tool("sudo", "podman", "run", "--rm", "--pull=always", "--network=none", LATEST, "sh", "-c",
                "f=/usr/share/nizho/left-out.tsv; [ ! -e $f ] || cat $f").decode(errors="replace")
    subprocess.run(["sudo", "podman", "rmi", LATEST], capture_output=True)     # it takes a lot of room
    return {line.split("\t")[0] for line in text.splitlines()}


def last_change_was_published():
    """Did the last run on main that was not a weekly one end well? When GitHub does not say so clearly: no."""
    runs = []
    try:
        for event in ("push", "workflow_dispatch"):
            runs += api(f"actions/workflows/image.yml/runs?branch=main&event={event}&per_page=1")["workflow_runs"]
        return max(runs, key=lambda r: r["run_number"])["conclusion"] == "success"
    except (Stop, KeyError, TypeError, ValueError):
        return False


def decide(event, missing, before, settled):
    """Why this image may not be published, or None. before() gives the ids missing from the published one, settled()
    says whether main holds nothing that was stopped.

    In most runs somebody changed Nizho and is there to look. A part that people have today and that is gone now is
    either our own mistake or something to decide. The weekly run brings security updates and nobody watches it. When
    main is what was published last, only Fedora can have changed something, and up to three parts may go. Otherwise it
    would publish the very mistake that stopped a push, so it is as strict as one."""
    if not missing:
        return None
    if event == "schedule":
        if len(missing) > MOST_IN_A_WEEKLY_RUN:
            return f"{len(missing)} parts are missing, and the weekly run publishes with {MOST_IN_A_WEEKLY_RUN} at most"
        if settled():
            return None
        tell("The last run on main that was not a weekly one did not end well, or GitHub did not say. So this run is checked like a push.")
    published = before()
    gone = [part for part in missing if part not in published]
    return "missing here, but in the published version: " + ", ".join(gone) if gone else None


def gate():
    missing = [part for part, _ in json.loads(env("LEFT_OUT"))]
    if os.environ.get("BREAK_PARTS"):
        tell("Not checked against the published version: parts were broken on purpose.")
        return
    if os.environ.get("PUBLISH_ANYWAY") == "true":
        tell("**publish_anyway** was chosen: this image goes on whatever it is missing.")
        return
    why = decide(env("GITHUB_EVENT_NAME"), missing, missing_from_latest, last_change_was_published)
    if why:
        tell(f"### Stopped\n{why}. Repair it (docs/LEFT-OUT-PARTS.md). If an update cannot wait for that: Actions > Image > "
             "Run workflow, with publish_anyway.")
        raise Stop(why)


# ---- issues -----------------------------------------------------------------------------------

def make_issue(title, body):
    if LABEL not in {l["name"] for l in api("labels?per_page=100")}:
        api("labels", "POST", {"name": LABEL, "color": "fbca04",
                               "description": "A part of Nizho that the newest build came without; opened and closed by the Image workflow"}, tries=1)
    issue = api("issues", "POST", {"title": title, "body": body, "labels": [LABEL]}, tries=1)
    if LABEL not in {l["name"] for l in issue["labels"]}:
        raise Stop(f"issue #{issue['number']} was opened without the label {LABEL}; add it by hand")
    return issue


def body_of(part, why, run, url):
    name, instead = known()[part]
    return (f"The newest build of main came without this part, because a step for it failed.\n\n"
            f"**What people have instead:** {instead}\n\n**What went wrong:** `{why}`\n\n**Run:** {url} (it says whether this "
            "build was published)\n\nHow to repair it: docs/LEFT-OUT-PARTS.md. This text follows the newest run, and the issue "
            f"closes by itself when a build has the part again.\n\n<!-- left-out {part} run {run} -->")


def issues():
    if env("GITHUB_REPOSITORY") != REPOSITORY or env("GITHUB_REF") != "refs/heads/main":
        raise Stop("this runs only on main of " + REPOSITORY)
    parts = json.loads(env("LEFT_OUT"))
    run = int(env("GITHUB_RUN_NUMBER"))
    url = f"https://github.com/{REPOSITORY}/actions/runs/{int(env('GITHUB_RUN_ID'))}"
    if any(i not in known() for i, _ in parts):
        raise Stop("a part with an unknown name")
    is_open = {}
    for issue in api(f"issues?state=open&labels={LABEL}&sort=created&direction=asc&per_page=100"):
        mark = MARK.search(issue["body"] or "")
        if mark and issue["user"]["login"] == BOT:
            is_open.setdefault(mark.group(1), (int(issue["number"]), int(mark.group(2))))
    for part, why in parts:
        text = body_of(part, plain(why), run, url)
        if part not in is_open:
            issue = make_issue(f"Left out of the image: {known()[part][0]}", text)
            tell(f"Issue #{issue['number']} opened: {part}.")
        elif is_open[part][1] <= run:
            api(f"issues/{is_open[part][0]}", "PATCH", {"body": text}, tries=1)
            tell(f"Issue #{is_open[part][0]} brought up to date: {part}.")
    for part, (number, seen) in is_open.items():
        # An older run that ends late says nothing about a newer image.
        if part not in dict(parts) and seen < run:
            api(f"issues/{number}/comments", "POST", {"body": f"This build has the part again: {url}"}, tries=1)
            api(f"issues/{number}", "PATCH", {"state": "closed"}, tries=1)
            tell(f"Issue #{number} closed: {part} is back.")


def main(argv):
    try:
        if len(argv) in (3, 4) and argv[1] == "summary":
            summary(*argv[2:])
        elif argv[1:] in (["asked"], ["gate"], ["issues"]):
            {"asked": asked, "gate": gate, "issues": issues}[argv[1]]()
        else:
            print(__doc__, file=sys.stderr)
            return 2
    except (Stop, KeyError, TypeError, ValueError, OSError) as e:
        text = " ".join(str(e).split()) if isinstance(e, Stop) else f"unexpected answer ({e.__class__.__name__})"
        print(f"::error::{text}")
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
