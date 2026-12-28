#!/usr/bin/env python3
"""menu-without.py PROGRAM FILE: takes the entries that start PROGRAM out of a right-click menu file (KDE's service
menus). The file goes when nothing is left in it. A file that is not there is fine."""
import re
import sys
from pathlib import Path


def without(text, program):
    parts = re.split(r"(?m)^(?=\[)", text)
    dropped = set()
    kept = []
    for part in parts:
        action = re.match(r"\[Desktop Action ([^\]]+)\]", part)
        if action and re.search(rf"(?m)^Exec=(\S*/)?{re.escape(program)}(\s|$)", part):
            dropped.add(action.group(1))
        else:
            kept.append(part)
    left = re.search(r"(?m)^Actions=(.*)$", text)
    names = [n for n in left.group(1).split(";") if n and n not in dropped]
    return re.sub(r"(?m)^Actions=.*$", lambda _: "Actions=" + "".join(n + ";" for n in names), "".join(kept)) if names else None


def main(program, file):
    file = Path(file)
    if not file.is_file():
        return
    text = without(file.read_text(encoding="utf-8"), program)
    if text is None:
        file.unlink()
    else:
        file.write_text(text.rstrip("\n") + "\n", encoding="utf-8")


if __name__ == "__main__":
    main(*sys.argv[1:])
