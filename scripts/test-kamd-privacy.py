#!/usr/bin/env python3
"""Check the activity manager default that stops it recording opened files."""
import configparser
import os
import re
import sys
import xml.etree.ElementTree as ET
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
GROUP = "Plugin-org.kde.ActivityManager.Resources.Scoring"
fails = []


def fail(msg):
    fails.append(msg)
    print("FAIL", msg)


cp = configparser.ConfigParser(interpolation=None)
cp.optionxform = str
cp.read(ROOT / "system/kactivitymanagerd-pluginsrc")
if cp.sections() != [GROUP]:
    fail(f"groups are {cp.sections()}")
else:
    if dict(cp[GROUP]) != {"what-to-remember": "2", "keep-history-for": "1"}:
        fail(f"values are {dict(cp[GROUP])}")

cf = (ROOT / "Containerfile").read_text()
m = re.search(r"^FROM scratch AS files$(.*?)^FROM scratch AS bins$", cf, re.S | re.M)
line = "COPY system/kactivitymanagerd-pluginsrc /etc/xdg/kactivitymanagerd-pluginsrc"
if not m or line not in m.group(1).splitlines():
    fail("Containerfile COPY line missing from the files stage")

kcfg = os.environ.get("KCFG")
if kcfg:
    ns = "{http://www.kde.org/standards/kcfg/1.0}"
    root = ET.parse(kcfg).getroot()
    keys = set()
    for g in root.iter(ns + "group"):
        if g.get("name") == GROUP:
            keys |= {e.get("key") or e.get("name") for e in g.iter(ns + "entry")}
    for k in cp[GROUP] if GROUP in cp else []:
        if k not in keys:
            fail(f"{k} is not a key of the schema (has {sorted(keys)})")
if fails:
    sys.exit(1)
print("ok" + (" (checked against the schema)" if kcfg else ""))
