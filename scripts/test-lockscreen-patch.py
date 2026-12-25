#!/usr/bin/env python3
"""The lock screen patch: every block must be found exactly once, and a changed file must stop the build untouched.

The blocks are checked against Plasma's real file in the image build; here a stand-in is made from them.
"""
import os
import subprocess
import sys
import tempfile

HERE = os.path.dirname(os.path.abspath(__file__))
SCRIPT = os.path.join(HERE, "..", "desktop", "lockscreen", "nizho-lockscreen-patch.py")
scope = {"__name__": "patch", "__file__": SCRIPT}
exec(compile(open(SCRIPT, encoding="utf-8").read(), SCRIPT, "exec"), scope)
EDITS = scope["EDITS"]


def patched(text):
    with tempfile.TemporaryDirectory() as d:
        path = os.path.join(d, "LockScreenUi.qml")
        open(path, "w", encoding="utf-8").write(text)
        p = subprocess.run([sys.executable, "-I", SCRIPT, path], capture_output=True, text=True)
        return p.returncode, open(path, encoding="utf-8").read(), sorted(os.listdir(d))


plain = "\n".join(old for old, _ in EDITS)
rc, out, files = patched(plain)
assert rc == 0 and files == ["LockScreenUi.qml", "NizhoPassword.qml"], (rc, files)
assert all(new in out for _, new in EDITS)
assert "pamTimeout" not in out and "pendingPassword" not in out
for i, (old, _) in enumerate(EDITS):
    for broken in (plain.replace(old, ""), plain + "\n" + old):
        rc, out, files = patched(broken)
        assert rc != 0 and out == broken and files == ["LockScreenUi.qml"], f"block {i}"
print("OK")
