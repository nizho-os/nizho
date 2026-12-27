#!/usr/bin/env python3
"""Crest's shared core (the parts with no look in them) matches its manifest.

desktop/nizho-crest/shared.sha256 (`sha256sum` format) lists the core files. This script fails when
a listed file is missing or its sha256 differs from the manifest, or when a file in the shared set
is not listed. After an intended change to the core, regenerate the manifest with --update.

There was also a pin to the manifest of ArkaOS's copy of these files. ArkaOS is frozen since
20 December 2026, so that check and its pin file are gone.

  scripts/test-crest-shared.py            check
  scripts/test-crest-shared.py --update   rewrite the manifest from the files
"""
import hashlib
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
DIR = ROOT / "desktop/nizho-crest"
SHARED = ["main.cpp", "CMakeLists.txt", "media.h", "media.cpp", "cover.h", "cover.cpp", "power.h", "power.cpp", "computer.h", "computer.cpp", "countdown.h", "countdown.cpp", "clips.h", "clips.cpp", "qml/Shell.qml", "qml/Rest.qml", "qml/Motion.js", "qml/Spring.qml", "qml/Song.qml", "qml/Contour.js",
          "tests/tst_contour.qml", "tests/tst_motion.qml"]


def digest(p):
    return hashlib.sha256(p.read_bytes()).hexdigest()


def main():
    if not DIR.is_dir():
        print("FAIL: no Crest directory (desktop/nizho-crest)")
        return 1
    manifest = DIR / "shared.sha256"
    if "--update" in sys.argv:
        manifest.write_text("".join(f"{digest(DIR / f)}  {f}\n" for f in SHARED))
        print(f"wrote {manifest.relative_to(ROOT)}")
        return 0
    if not manifest.is_file():
        print(f"FAIL: {manifest.relative_to(ROOT)} is missing")
        return 1
    listed = {}
    for line in manifest.read_text().splitlines():
        if line.strip():
            h, _, f = line.partition("  ")
            listed[f.strip()] = h.strip()
    bad = []
    for f in SHARED:
        if f not in listed:
            bad.append(f"{f}: not in the manifest")
        elif not (DIR / f).is_file():
            bad.append(f"{f}: file missing")
        elif digest(DIR / f) != listed[f]:
            bad.append(f"{f}: sha256 differs from the manifest")
    for f in listed:
        if f not in SHARED:
            bad.append(f"{f}: listed but not a shared file")
    if bad:
        print("FAIL: Crest shared core out of sync")
        for b in bad:
            print("  " + b)
        return 1
    print(f"ok: {len(SHARED)} shared files match {manifest.relative_to(ROOT)}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
