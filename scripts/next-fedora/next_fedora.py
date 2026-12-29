#!/usr/bin/env python3
"""The trial build for the next Fedora: goes through every step and lists all that failed, not only the first.

    next_fedora.py copy RELEASE FILE      write FILE: the Containerfile for Fedora RELEASE, in which a failed step does not end
                                          the build (go-on.sh)
    next_fedora.py report RELEASE LOG CODE   write what the build's log says to the run's summary; CODE is podman's exit code

Called by next-fedora.yml. The copy is for that workflow only: an image built from it can have holes and is never pushed.
The log holds output of compilers and dnf, text nobody checked: it is only shown as code in a table.
Exit codes: 0 the image can be built on that release; 1 it cannot, or an error; 2 wrong arguments.
"""
import importlib.util
import os
import re
import sys
from pathlib import Path

HERE = Path(__file__).resolve().parent
ROOT = HERE.parent.parent
sys.dont_write_bytecode = True
spec = importlib.util.spec_from_file_location("left_out", ROOT / "scripts/release/left_out.py")
left_out = importlib.util.module_from_spec(spec)
spec.loader.exec_module(left_out)

STEP = re.compile(r"RUN((?:\s+--\S+|\s*\\\n)*)\s+")
NOTE = re.compile(r"^next-fedora\t([0-9]+)\t([0-9]+)\t(.*)$", re.M)
LEFT = re.compile(r"left out of this image: ([a-z-]+) \((.*)\)$", re.M)


def instructions(text):
    """[(line number, whole instruction with its continuation lines)], comments and empty lines as instructions of their own."""
    lines, found, i = text.splitlines(keepends=True), [], 0
    while i < len(lines):
        start, whole = i, lines[i]
        if not lines[i].lstrip().startswith("#"):
            while (lines[i].rstrip().endswith("\\") or lines[i].lstrip().startswith("#")) and i + 1 < len(lines):
                i += 1
                whole += lines[i]
        i += 1
        found.append((start + 1, whole))
    return found


def stages(text):
    """{first line: (name, image)} in the order of the file."""
    found = {}
    for line, whole in instructions(text):
        words = whole.split()
        if words[:1] == ["FROM"]:
            rest = [w for w in words[1:] if not w.startswith("--")]
            found[line] = (rest[2] if len(rest) == 3 else "the image", rest[0])
    return found


def trial(text, release):
    """The Containerfile with go-on.sh as the shell of every stage."""
    wanted = {}
    for _, whole in instructions(text):
        words = whole.replace("\\\n", " ").split()
        if words[:1] == ["COPY"]:
            origin = [w[7:] for w in words if w.startswith("--from=")]
            if origin:
                wanted.setdefault(origin[0], []).extend([w for w in words[1:] if not w.startswith("--")][:-1])
        for mount in [dict(f.partition("=")[::2] for f in w[8:].split(",")) for w in words if w.startswith("--mount=")]:
            if words[0] == "RUN" and "from" in mount and mount.get("source", "/") != "/":
                wanted.setdefault(mount["from"], []).append(mount["source"].rstrip("/") + "/")
    text, count = re.subn(r"^ARG FEDORA_VERSION=[0-9]+$", f"ARG FEDORA_VERSION={release}", text, flags=re.M)
    if count != 1:
        raise ValueError("no single line ARG FEDORA_VERSION= in the Containerfile")
    begins, out, stage, has_shell = stages(text), [], None, False

    def close():
        # What another stage takes from this one must be there and a folder must hold something, or the build ends at that
        # place. The step that should have made it is in the list already.
        if has_shell and wanted.get(stage):
            out.append("RUN " + "; ".join(
                (f'[ -n "$(ls -A {p} 2>/dev/null)" ] || {{ echo "next-fedora: {p} was not made"; mkdir -p {p}; : > {p}.not-made; }}'
                 if p.endswith("/") else
                 f'[ -e {p} ] || {{ echo "next-fedora: {p} was not made"; mkdir -p {os.path.dirname(p)}; : > {p}; }}')
                for p in dict.fromkeys(wanted[stage])) + "\n")

    for line, whole in instructions(text):
        if line in begins:
            close()
            stage, image = begins[line]
            has_shell = image != "scratch"
            out.append(whole)
            if has_shell:
                out.append("COPY --chmod=755 scripts/next-fedora/go-on.sh /usr/bin/nizho-go-on\n"
                           'SHELL ["/bin/sh", "/usr/bin/nizho-go-on"]\n')
        elif whole.startswith("RUN"):
            found = STEP.match(whole)
            if not found or whole[found.end():].startswith(("[", "<<")):
                raise ValueError(f"line {line} of the Containerfile is a RUN step this program cannot read")
            out.append(f"{whole[:found.end()]}: line {line}; {whole[found.end():]}")
        else:
            out.append(whole)
    close()
    return "".join(out)


def cell(text):
    return left_out.plain(text).replace("|", "/")


def report(release, log, code):
    text = (ROOT / "Containerfile").read_text()
    begins, steps = stages(text), dict(instructions(text))
    failed = {}
    for line, _, why in NOTE.findall(log):
        failed.setdefault(int(line), []).append(why)
    ended = code != "0"
    head = {0: "every step went through"}.get(len(failed), f"{len(failed)} step{'s' * (len(failed) != 1)} failed")
    words = [f"### Fedora {release}: {head}{', and the build did not get to its end' if ended else ''}"]
    if failed:
        rows = []
        for line in sorted(failed):
            stage = [name for first, (name, _) in begins.items() if first <= line][-1:] or ["?"]
            whole = steps.get(line, "")
            command = STEP.sub("", whole, count=1).replace("\\\n", " ")
            rows.append(f"| {line} | {stage[0]} | `{cell(command)[:90]}` | `{cell('; '.join(failed[line]))}` |")
        words.append("In this order. Each of them would stop the real image. A later one can be the result of an earlier one, so repair "
                     "from the top.\n\n| Line | Stage | Step | What went wrong |\n|---|---|---|---|\n" + "\n".join(rows))
    if ended:
        last = [l for l in log.splitlines() if l.startswith("Error:")][-1:] or ["no message from podman; see the steps before"]
        why = "The time was over." if code in ("124", "137") else f"`{cell(last[0])}`"
        words.append(f"**Not every step was tried.** {why}")
    parts = {i: why for i, why in LEFT.findall(log) if i in left_out.known()}
    if parts:
        words.append("**Left out, and the image has Fedora's or KDE's part instead** (docs/LEFT-OUT-PARTS.md)\n\n| Part | Why |\n|---|---|\n"
                     + "\n".join(f"| {left_out.known()[i][0]} (`{i}`) | `{cell(why)}` |" for i, why in parts.items()))
    elif not ended:
        words.append("No part was left out.")
    words.append("A trial build. Nothing was pushed, signed or started, so this does not show that the image works on that release.")
    left_out.rel.tell("\n\n".join(words))
    return 1 if failed or ended else 0


def main(argv):
    try:
        if len(argv) == 4 and argv[1] == "copy":
            Path(argv[3]).write_text(trial((ROOT / "Containerfile").read_text(), int(argv[2])))
            return 0
        if len(argv) == 5 and argv[1] == "report":
            log = Path(argv[3])
            return report(int(argv[2]), log.read_text(errors="replace") if log.exists() else "", argv[4])
    except (OSError, ValueError) as e:
        print(f"::error::{' '.join(str(e).split())}")
        return 1
    print(__doc__, file=sys.stderr)
    return 2


if __name__ == "__main__":
    sys.exit(main(sys.argv))
