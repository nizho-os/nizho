#!/usr/bin/env python3
"""nizhod signals READY only after a full check with repairs, so the unit's TimeoutStartSec
must be above the worst case that check can take. Run with: python3 -I scripts/test-nizhod-unit-timeout.py"""
import re
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
unit = (ROOT / "nizhod/nizhod.service").read_text()
rec = (ROOT / "nizhod/src/reconcile.rs").read_text()
main = (ROOT / "nizhod/src/main.rs").read_text()


def seconds(text):
    m = re.fullmatch(r"(\d+)(s|sec|min|m)?", text.strip())
    assert m, f"cannot read time {text!r}"
    return int(m.group(1)) * (60 if m.group(2) in ("min", "m") else 1)


assert re.search(r"^Type=notify\s*$", unit, re.M), "unit is not Type=notify"
m = re.search(r"^TimeoutStartSec=(\S+)\s*$", unit, re.M)
assert m, "TimeoutStartSec is not set; systemd's 90 s default would apply"
timeout = seconds(m.group(1))

# Per control: observe (in observe()), enforce, observe again.
observe = int(re.search(r"async fn observe.*?from_secs\((\d+)\)", rec, re.S).group(1))
enforce = int(re.search(r"timeout\(Duration::from_secs\((\d+)\), e\.enforce\(\)\)", rec).group(1))
vec_body = re.search(r"Arc::new\(vec!\[(.*?)\]\);", main, re.S).group(1)
controls = len(re.findall(r"Box::new\(", vec_body))
assert controls >= 6, f"found only {controls} controls in main.rs"

worst = controls * (observe + enforce + observe)
print(f"worst case {controls} x ({observe}+{enforce}+{observe}) = {worst} s; TimeoutStartSec = {timeout} s")
assert timeout > worst, f"TimeoutStartSec {timeout} s is not above the worst case {worst} s"
print("ok")
sys.exit(0)
