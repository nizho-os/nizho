#!/usr/bin/env python3
"""The lock screen patch: every block must be found exactly once, and a changed file must stop the build untouched.

Two of Plasma's files are edited. If a block is missing in either one, neither may change, and no helper may be
copied. The blocks are checked against Plasma's real files in the image build; here stand-ins are made from them.
"""
import os
import subprocess
import sys
import tempfile

HERE = os.path.dirname(os.path.abspath(__file__))
SCRIPT = os.path.join(HERE, "..", "desktop", "lockscreen", "nizho-lockscreen-patch.py")
scope = {"__name__": "patch", "__file__": SCRIPT}
exec(compile(open(SCRIPT, encoding="utf-8").read(), SCRIPT, "exec"), scope)
FILES = scope["FILES"]
NEEDS = scope.get("NEEDS", {})      # names the new code uses that are in none of the blocks
assert sorted(FILES) == ["LockScreenUi.qml", "MainBlock.qml"], sorted(FILES)


def patched(texts):
    with tempfile.TemporaryDirectory() as d:
        for name, text in texts.items():
            open(os.path.join(d, name), "w", encoding="utf-8").write(text)
        p = subprocess.run([sys.executable, "-I", SCRIPT, d], capture_output=True, text=True)
        out = {name: open(os.path.join(d, name), encoding="utf-8").read() for name in texts}
        return p.returncode, out, sorted(os.listdir(d))


plain = {name: "\n".join([old for old, _ in edits] + NEEDS.get(name, [])) for name, edits in FILES.items()}
rc, out, files = patched(plain)
assert rc == 0 and files == ["LockScreenUi.qml", "MainBlock.qml", "NizhoClock.qml", "NizhoPassword.qml"], (rc, files)
for name, edits in FILES.items():
    assert all(new in out[name] for _, new in edits), name
assert "pamTimeout" not in out["LockScreenUi.qml"] and "pendingPassword" not in out["LockScreenUi.qml"]
# The key is looked at before the field takes it, and the view is told to show the field.
assert "nizhoPassword.onlyWakes(event, text, sessionManager.lockScreenUiVisible)" in out["MainBlock.qml"]
assert "onWake: lockScreenRoot.uiVisible = true" in out["LockScreenUi.qml"]
# The clock's place and size come from NizhoClock.qml; nothing scales the clock or its shadow any more.
assert "x: nizhoClock.clockX" in out["LockScreenUi.qml"] and "idle: !lockScreenRoot.uiVisible" in out["LockScreenUi.qml"]
assert "scale:" not in out["LockScreenUi.qml"] and "anchors.horizontalCenter: parent.horizontalCenter" not in out["LockScreenUi.qml"]
for name, edits in FILES.items():
    for i, (old, _) in enumerate(edits):
        for broken in (plain[name].replace(old, ""), plain[name] + "\n" + old):
            texts = dict(plain, **{name: broken})
            rc, out, files = patched(texts)
            assert rc != 0 and out == texts and files == ["LockScreenUi.qml", "MainBlock.qml"], f"{name}, block {i}"
# The blocks are all there, but Plasma gave a name that the new code uses another one. Without this check the
# patch says "applied", the key counts as "only the clock shows", and Enter never signs in.
USED = {
    "LockScreenUi.qml": ["id: lockScreenRoot", "property bool uiVisible", "lockScreenUiVisible: lockScreenRoot.uiVisible",
                         "initialItem: MainBlock", "import org.kde.kirigami as Kirigami"],
    "MainBlock.qml": ["id: sessionManager", "property bool lockScreenUiVisible", "signal passwordResult(string password)"],
}
assert NEEDS == USED, NEEDS
for name, lines in USED.items():
    for line in lines:
        for broken in (line + "Now", "changed"):
            texts = dict(plain, **{name: plain[name].replace(line, broken)})
            assert texts != plain
            rc, out, files = patched(texts)
            assert rc != 0 and out == texts and files == ["LockScreenUi.qml", "MainBlock.qml"], f"{name}: {line}"
# A file that is not there at all stops it too, and the other one stays as it was.
for name in FILES:
    texts = {other: text for other, text in plain.items() if other != name}
    with tempfile.TemporaryDirectory() as d:
        for other, text in texts.items():
            open(os.path.join(d, other), "w", encoding="utf-8").write(text)
        p = subprocess.run([sys.executable, "-I", SCRIPT, d], capture_output=True, text=True)
        assert p.returncode != 0 and sorted(os.listdir(d)) == sorted(texts), name
        assert all(open(os.path.join(d, other), encoding="utf-8").read() == text for other, text in texts.items())
print("OK")
