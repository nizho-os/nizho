#!/usr/bin/env python3
"""The lock screen patch: every block must be found exactly once, and a changed file must stop the build untouched.

Two of Plasma's files are edited, and the PAM service that only the lock screen asks. If a block is missing in one of
them, none may change, and no helper may be copied. The blocks are checked against Plasma's real files in the image
build; here stand-ins are made from them.
"""
import os
import re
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


ALL = ["LockScreenUi.qml", "MainBlock.qml"]
KDE = "auth        substack      password-auth\nauth        include       postlogin\n\naccount     required      pam_nologin.so\n"
work = tempfile.TemporaryDirectory()
MODULE, OTHER = (os.path.join(work.name, name) for name in ("wait.so", "other.so"))
for path, name in ((MODULE, "pam_sm_authenticate"), (OTHER, "something_else")):
    subprocess.run(["gcc", "-shared", "-fPIC", "-xc", "-o", path, "-"], input=f"int {name}(void) {{ return 0; }}", text=True, check=True)


def patched(texts, pam=KDE, greeter=b"x\0kde\0kde-fingerprint\0", module=MODULE):
    """The result, the files, their names, and the PAM file."""
    with tempfile.TemporaryDirectory() as d, tempfile.TemporaryDirectory() as etc:
        for name, text in texts.items():
            open(os.path.join(d, name), "w", encoding="utf-8").write(text)
        rules = os.path.join(etc, "kde")
        if pam is not None:
            open(rules, "w").write(pam)
        if greeter is not None:
            open(os.path.join(etc, "kscreenlocker_greet"), "wb").write(greeter)
        p = subprocess.run([sys.executable, "-I", SCRIPT, d, rules, etc, module], capture_output=True, text=True)
        out = {name: open(os.path.join(d, name), encoding="utf-8").read() for name in texts}
        assert p.returncode == 0 or p.stderr.startswith("nizho-lockscreen-patch: "), p.stderr
        return p.returncode, out, sorted(os.listdir(d)), open(rules).read() if pam is not None else None


plain = {name: "\n".join([old for old, _ in edits] + NEEDS.get(name, [])) for name, edits in FILES.items()}
rc, out, files, pam = patched(plain)
assert rc == 0 and files == [*ALL, "NizhoClock.qml", "NizhoPassword.qml", "NizhoWait.qml"], (rc, files)
# Before the password is asked for and after it was judged, and never able to refuse or to let in.
assert pam == KDE.replace("auth        substack      password-auth\n", """auth        optional      pam_nizho_lock_wait.so
auth        substack      password-auth
auth        optional      pam_nizho_lock_wait.so typed
"""), pam
for name, edits in FILES.items():
    assert all(new in out[name] for _, new in edits), name
assert "pamTimeout" not in out["LockScreenUi.qml"] and "pendingPassword" not in out["LockScreenUi.qml"]
# The key is looked at before the field takes it, and the view is told to show the field.
assert "nizhoPassword.onlyWakes(event, text, sessionManager.lockScreenUiVisible)" in out["MainBlock.qml"]
assert "onWake: lockScreenRoot.uiVisible = true" in out["LockScreenUi.qml"]
# The clock's place and size come from NizhoClock.qml; nothing scales the clock or its shadow any more.
assert "x: nizhoClock.clockX" in out["LockScreenUi.qml"] and "idle: !lockScreenRoot.uiVisible" in out["LockScreenUi.qml"]
assert "scale:" not in out["LockScreenUi.qml"] and "anchors.horizontalCenter: parent.horizontalCenter" not in out["LockScreenUi.qml"]
# A lock screen that starts anew during a wait shows the field off from the first moment. Without these it keeps the light words.
assert "Kirigami.Theme.inherit: false" in out["MainBlock.qml"] and "Kirigami.Theme.colorSet: Kirigami.Theme.View" in out["MainBlock.qml"]
# During the wait only the field and its arrow are off. The block with Sleep and Switch User is not.
assert out["MainBlock.qml"].count("enabled: !nizhoWait.waiting") == 2 and "enabled: !nizhoWait" not in out["LockScreenUi.qml"]
# How the wait is tied into Plasma's screen. The tests of the parts (tst_lock_wait.qml) do not see these lines.
for why, lines in {
    "no key and no kept password is taken": "paused: nizhoWait.waiting",
    "what was typed goes when it begins": "nizhoPassword.forget();\nroot.clearPassword();\nsteady(mainBlock);",
    "the time left is shown alone, not Plasma's way": "if (nizhoWait.heard(authenticator.infoMessage)) {\nreturn;\n}\nlockScreenUi.handleMessage(authenticator.infoMessage);",
    "and as minutes and seconds": "if (nizhoWait.waiting) {\nreturn nizhoWait.line;",
    "the question for the password ends it": "if (authenticator.promptForSecret) {\nnizhoWait.end();",
    "Escape and the clock do not end the check that waits": "} else if (!nizhoWait.waiting) {",
    "a key during it is no part of a password": "if (nizhoWait.waiting) {\nnizhoPassword.tooEarly(event);",
    "a check that died is started again": "nizhoPassword.stopped();\nauthenticator.stopAuthenticating(); // the timer below",
}.items():
    assert lines in re.sub(r"\n\s+", "\n", out["LockScreenUi.qml"]), why
assert "cursorVisible: visible && enabled" in out["MainBlock.qml"]
for name, edits in FILES.items():
    for i, (old, _) in enumerate(edits):
        for broken in (plain[name].replace(old, ""), plain[name] + "\n" + old):
            texts = dict(plain, **{name: broken})
            rc, out, files, pam = patched(texts)
            assert rc != 0 and out == texts and files == ALL and pam == KDE, f"{name}, block {i}"
# The blocks are all there, but Plasma gave a name that the new code uses another one. Without this check the
# patch says "applied", the key counts as "only the clock shows", and Enter never signs in.
USED = {
    "LockScreenUi.qml": ["id: lockScreenUi", "id: lockScreenRoot", "id: mainBlock", "property bool uiVisible", "lockScreenUiVisible: lockScreenRoot.uiVisible",
                         "initialItem: MainBlock", "import org.kde.kirigami as Kirigami"],
    "MainBlock.qml": ["id: sessionManager", "property bool lockScreenUiVisible", "signal passwordResult(string password)",
                      "import org.kde.kirigami as Kirigami"],
}
assert NEEDS == USED, NEEDS
for name, lines in USED.items():
    for line in lines:
        for broken in (line + "Now", "changed"):
            texts = dict(plain, **{name: plain[name].replace(line, broken)})
            assert texts != plain
            rc, out, files, pam = patched(texts)
            assert rc != 0 and out == texts and files == ALL and pam == KDE, f"{name}: {line}"
# A file that is not there at all stops it too, and the other one stays as it was.
for name in FILES:
    texts = {other: text for other, text in plain.items() if other != name}
    rc, out, files, pam = patched(texts)
    assert rc != 0 and out == texts and files == sorted(texts) and pam == KDE, name
# Fedora changed its PAM file, Plasma asks another service, or the module does not load: the wait would be shown but
# never served, or served and not counted.
for why, change in {
    "no PAM file": {"pam": None}, "no password line": {"pam": "auth include system-login\n"}, "two of them": {"pam": KDE + KDE},
    "only in a comment": {"pam": KDE.replace("auth        substack", "#auth        substack")}, "patched already": {"pam": pam.replace("auth", "auth", 1) + "# pam_nizho_lock_wait\n"},
    "another service": {"greeter": b"x\0kde-fingerprint\0kscreenlocker\0"}, "no greeter": {"greeter": None},
    "no module": {"module": "/nonexistent.so"}, "something else": {"module": OTHER}, "not a library": {"module": SCRIPT},
}.items():
    rc, out, files, rules = patched(plain, **change)
    assert rc != 0 and out == plain and files == ALL and rules == change.get("pam", KDE), why
print("OK")
