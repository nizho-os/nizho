#!/usr/bin/env python3
"""Crest's shared core must be byte-identical in Nizho and ArkaOS.

Each repo keeps a manifest (shared.sha256, `sha256sum` format) next to the Crest sources and the
same files. This script fails when a listed file is missing or its sha256 differs from the manifest,
or when a file in the shared set is not listed. After an intended change to the shared core, make
it in the Nizho copy first, copy the files to ArkaOS, and regenerate both manifests with --update.

This script checks ONE repo. What ties the two repos together is shared.peer.sha256: the sha256 of
the other repo's shared.sha256 as it was when the pin was written. The check needs this repo's
manifest to hash to that pin, so editing the shared core in one repo (and running --update) fails
until the same files reach the other repo and both pins are rewritten.

  scripts/test-crest-shared.py                     check
  scripts/test-crest-shared.py --update            rewrite the manifest from the files
  scripts/test-crest-shared.py --pin-peer PATH     pin the sha256 of the other repo's shared.sha256
"""
import hashlib
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
DIR = next((ROOT / d for d in ("desktop/nizho-crest", "arka-crest") if (ROOT / d).is_dir()), None)
SHARED = ["main.cpp", "CMakeLists.txt", "qml/Shell.qml", "qml/Motion.js", "qml/Contour.js",
          "tests/tst_contour.qml", "tests/tst_motion.qml"]


def digest(p):
    return hashlib.sha256(p.read_bytes()).hexdigest()


def main():
    if DIR is None:
        print("FAIL: no Crest directory (desktop/nizho-crest or arka-crest)")
        return 1
    manifest = DIR / "shared.sha256"
    if "--update" in sys.argv:
        manifest.write_text("".join(f"{digest(DIR / f)}  {f}\n" for f in SHARED))
        print(f"wrote {manifest.relative_to(ROOT)}")
        return 0
    pin = DIR / "shared.peer.sha256"
    if "--pin-peer" in sys.argv:
        i = sys.argv.index("--pin-peer")
        if i + 1 >= len(sys.argv) or not Path(sys.argv[i + 1]).is_file():
            print("FAIL: --pin-peer needs the path of the other repo's shared.sha256")
            return 1
        pin.write_text(digest(Path(sys.argv[i + 1])) + "\n")
        print(f"wrote {pin.relative_to(ROOT)}")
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
    if not pin.is_file():
        bad.append(f"{pin.relative_to(ROOT)} is missing (pin the other repo's manifest with --pin-peer)")
    elif pin.read_text().strip() != digest(manifest):
        bad.append(f"{manifest.name} differs from the other repo's manifest pinned in {pin.name}")
    if bad:
        print("FAIL: Crest shared core out of sync")
        for b in bad:
            print("  " + b)
        return 1
    print(f"ok: {len(SHARED)} shared files match {manifest.relative_to(ROOT)}, which matches the pinned peer manifest")
    return 0


if __name__ == "__main__":
    sys.exit(main())
