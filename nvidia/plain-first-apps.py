#!/usr/bin/python3 -I
"""Containerfile.nvidia, final stage: show apps with Nizho's own plain app sign, not their logo.

VideoLAN has not answered whether VLC's logo may stand in an image that also holds NVIDIA's closed
driver, so this image leaves that picture out. First apps (nizho-welcome) draws its plain sign for
a row whose "icon" is empty. The app itself stays in the list. Take this step out, or a name out
of LEAVE_OUT, when the answer is yes.

Usage: plain-first-apps.py FOLDER      (FOLDER is /usr/share/nizho)
"""
import json
import sys
from pathlib import Path

LEAVE_OUT = {"org.videolan.VLC"}

folder = Path(sys.argv[1])
listing = folder / "first-apps.json"
rows = json.loads(listing.read_text(encoding="utf-8"))
for row in rows:
    if row["id"] not in LEAVE_OUT or not row["icon"]:
        continue
    (folder / "first-apps-icons" / row["icon"]).unlink()
    row["icon"] = ""
    print(f"plain-first-apps: {row['id']} is shown with the plain sign")
listing.write_text("[\n" + ",\n".join("  " + json.dumps(row, ensure_ascii=False) for row in rows) + "\n]\n",
                   encoding="utf-8")
if left := [p.name for p in (folder / "first-apps-icons").iterdir() if p.stem in LEAVE_OUT]:
    sys.exit(f"plain-first-apps: still there: {left}")
