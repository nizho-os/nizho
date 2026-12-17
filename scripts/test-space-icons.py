#!/usr/bin/env python3
"""Check the Phosphor icons added for Nizho Spaces."""
import os
import re
import sys
import xml.etree.ElementTree as ET
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
DIR = ROOT / "nizho-shell/nizho-settings/icons/hicolor/scalable/actions"
ICONS = {
    "nizho-space-work-symbolic": "briefcase",
    "nizho-space-study-symbolic": "graduation-cap",
    "nizho-space-travel-symbolic": "airplane-tilt",
    "nizho-space-personal-symbolic": "house",
    "nizho-space-other-symbolic": "app-window",
    "nizho-plus-symbolic": "plus",
    "nizho-pencil-simple-symbolic": "pencil-simple",
    "nizho-check-symbolic": "check",
    "nizho-caret-down-symbolic": "caret-down",
}
SVG = "{http://www.w3.org/2000/svg}"
src = os.environ.get("PHOSPHOR_DIR")
fails = []


def fail(msg):
    fails.append(msg)
    print("FAIL", msg)


for name, source in ICONS.items():
    path = DIR / (name + ".svg")
    text = path.read_text()
    try:
        root = ET.fromstring(text)
    except ET.ParseError as e:
        fail(f"{name}: not XML ({e})")
        continue
    if root.get("viewBox") != "0 0 256 256":
        fail(f"{name}: viewBox")
    if root.get("fill") != "currentColor":
        fail(f"{name}: fill")
    if re.search(r"<style|<script|href|#[0-9a-fA-F]{3,8}\b", text):
        fail(f"{name}: style, script, href or hex colour")
    paths = root.findall(SVG + "path")
    if len(paths) != 1:
        fail(f"{name}: expected one path")
        continue
    if src:
        ref = ET.parse(Path(src) / (source + ".svg")).getroot().find(SVG + "path")
        if ref.get("d") != paths[0].get("d"):
            fail(f"{name}: path differs from Phosphor {source}")
if fails:
    sys.exit(1)
print(f"ok: {len(ICONS)} icons" + (" (compared with Phosphor)" if src else ""))
