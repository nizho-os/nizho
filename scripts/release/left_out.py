#!/usr/bin/env python3
"""The parts of Nizho an image came without (docs/LEFT-OUT-PARTS.md): on the run's page, and as issues.

    left_out.py summary FILE   write the image's list to the run's summary, and to the output "left_out"
    left_out.py issues         on main: one issue for each part in $LEFT_OUT, closed when the part is back

Called by image.yml. FILE is /usr/share/nizho/left-out.tsv from the image. The last field of a line comes from a
compiler or from dnf, so it is text nobody checked: it goes through files and variables only, never into a shell line,
and stands in the issue as one line of code. An issue that is open already gets the new text, so nobody is told twice.
Exit codes: 0 done; 1 an error; 2 wrong arguments.
"""
import importlib.util
import json
import re
import sys
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.dont_write_bytecode = True
spec = importlib.util.spec_from_file_location("release", HERE / "release.py")
rel = importlib.util.module_from_spec(spec)
spec.loader.exec_module(rel)

LABEL = "left-out"
rel.LABELS[LABEL] = ("fbca04", "A part of Nizho that the newest image came without; opened and closed by the Image workflow")
MARK = re.compile(r"<!-- left-out ([a-z-]+) run ([0-9]+) -->")


def known():
    rows = [l.split("\t") for l in (HERE.parent.parent / "system/build/parts.tsv").read_text().splitlines() if l and not l.startswith("#")]
    return {row[0]: row[1:] for row in rows}


def plain(text):
    """One line that can stand between two backticks and cannot begin a workflow command."""
    text = "".join(c for c in text if c.isprintable()).replace("`", "'").replace("::", ": :")
    return " ".join(text.split())[:300] or "no reason was given"


def read_list(text):
    """[[id, reason]] of the image's list. Names and explanations come from our own file, not from the image."""
    parts = []
    for line in text.splitlines():
        fields = line.split("\t")
        if len(fields) != 4 or fields[0] not in known():
            raise rel.Stop("the image's list of missing parts cannot be read")
        parts.append([fields[0], plain(fields[3])])
    return parts


def summary(file):
    parts = read_list(Path(file).read_text(errors="replace"))
    names = known()
    if parts:
        rel.tell("### Left out of this image\nThese did not fit Fedora's or KDE's files of today. The image has their parts "
                 "instead (docs/LEFT-OUT-PARTS.md).\n\n| Part | Why |\n|---|---|\n"
                 + "\n".join(f"| {names[i][0]} (`{i}`) | `{why.replace('|', '/')}` |" for i, why in parts))
    else:
        rel.tell("Nothing was left out of this image.")
    with open(rel.env("GITHUB_OUTPUT"), "a") as f:
        f.write("left_out=" + json.dumps(parts) + "\n")


def body_of(part, why, run, url):
    name, instead = known()[part]
    return (f"The newest image of main came without this part, because it did not fit Fedora's or KDE's files.\n\n"
            f"**What people have instead:** {instead}\n\n**What went wrong:** `{why}`\n\n**Run:** {url}\n\n"
            "Updates go on without it. How to repair it: docs/LEFT-OUT-PARTS.md. This text follows the newest run, and the issue "
            f"closes by itself when an image has the part again.\n\n<!-- left-out {part} run {run} -->")


def issues():
    rel.only_on_main()
    parts = json.loads(rel.env("LEFT_OUT"))
    run = int(rel.env("GITHUB_RUN_NUMBER"))
    url = f"https://github.com/{rel.REPOSITORY}/actions/runs/{int(rel.env('GITHUB_RUN_ID'))}"
    if any(i not in known() for i, _ in parts):
        raise rel.Stop("a part with an unknown name")
    is_open = {}
    for issue in rel.api(f"issues?state=open&labels={LABEL}&sort=created&direction=asc&per_page=100"):
        mark = MARK.search(issue["body"] or "")
        if mark and issue["user"]["login"] == rel.BOT:
            is_open.setdefault(mark.group(1), (int(issue["number"]), int(mark.group(2))))
    for part, why in parts:
        text = body_of(part, plain(why), run, url)
        if part not in is_open:
            issue = rel.make_issue(f"Left out of the image: {known()[part][0]}", text, LABEL)
            rel.tell(f"Issue #{issue['number']} opened: {part}.")
        elif is_open[part][1] <= run:
            rel.api(f"issues/{is_open[part][0]}", "PATCH", {"body": text}, tries=1)
            rel.tell(f"Issue #{is_open[part][0]} brought up to date: {part}.")
    for part, (number, seen) in is_open.items():
        # An older run that ends late says nothing about a newer image.
        if part not in dict(parts) and seen < run:
            rel.api(f"issues/{number}/comments", "POST", {"body": f"This image has the part again: {url}"}, tries=1)
            rel.api(f"issues/{number}", "PATCH", {"state": "closed"}, tries=1)
            rel.tell(f"Issue #{number} closed: {part} is back.")


def main(argv):
    try:
        if len(argv) == 3 and argv[1] == "summary":
            summary(argv[2])
        elif argv[1:] == ["issues"]:
            issues()
        else:
            print(__doc__, file=sys.stderr)
            return 2
    except (rel.Stop, KeyError, TypeError, ValueError, OSError) as e:
        text = " ".join(str(e).split()) if isinstance(e, rel.Stop) else f"unexpected answer ({e.__class__.__name__})"
        print(f"::error::{text}")
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
