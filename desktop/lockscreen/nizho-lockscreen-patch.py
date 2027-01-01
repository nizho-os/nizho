#!/usr/bin/python3
"""Restyle Plasma's session lock screen (Meta+L) to the Nizho design, at image build time.

While idle the time and the date stand to the left on one line, light and at the size of the approved picture;
when the password field appears the clock moves back above the account, where and as KDE draws it
(NizhoClock.qml, copied beside it). Only the clock block and a darkening over the wallpaper change. If Plasma's files no longer contain the exact blocks
and names below, this exits non-zero and nizho-part puts KDE's own lock screen back, so a changed upstream file can never ship
half-patched, and a renamed one can never keep Enter from signing in. kscreenlocker falls back to its
built-in locker if the QML fails to load. A mistake that still loads can block unlocking, so after a
change here test sleep with the field showing, a wrong password and two screens.

It also keeps a password that was typed before the check was ready (NizhoPassword.qml, copied beside it),
and with only the clock on screen a key shows the password field before the field takes the key: Space only
shows it, a character shows it and is typed. For that MainBlock.qml is edited too.

After five wrong passwords in a row there is a wait. pam_nizho_lock_wait.c counts and waits; the two lines that
call it go into /etc/pam.d/kde, the PAM service that only the lock screen asks (sign-in, sudo and the disk password
do not), and NizhoWait.qml shows the time left. All files are checked before any is written.

    nizho-lockscreen-patch.py LOCKSCREEN_FOLDER /etc/pam.d/kde /usr/libexec PAM_NIZHO_LOCK_WAIT.SO
"""
import ctypes
import os
import re
import shutil
import sys

EDITS = [
    ("""    property string pendingPassword

""", """    // Nizho: keep a password typed before the check asks for it.
    NizhoPassword {
        id: nizhoPassword
        check: authenticator
        paused: nizhoWait.waiting
        onWake: lockScreenRoot.uiVisible = true
    }

    // Nizho: the wait after five wrong passwords in a row. The check itself waits; this shows how long.
    NizhoWait {
        id: nizhoWait
        onStarted: words => {
            nizhoPassword.forget();
            root.clearPassword();
            steady(mainBlock);
            lockScreenUi.say(words);
        }
        onOver: words => lockScreenUi.say(words)
        onLost: {
            nizhoPassword.stopped();
            authenticator.stopAuthenticating(); // the timer below starts it again
        }
    }

    // For a screen reader. Each screen has a lock window, only the one with the keyboard speaks.
    function say(words) {
        if (Window.active) {
            mainBlock.mainPasswordBox.Accessible.announce(words);
        }
    }

"""),
    ("""        function onPromptChanged() {
            lockScreenUi.handleMessage(authenticator.prompt);
""", """        function onPromptChanged() {
            nizhoPassword.openPrompt();
            lockScreenUi.handleMessage(authenticator.prompt);
"""),
    ("""        function onPromptForSecretChanged() {
            mainBlock.showPassword = false;
""", """        function onPromptForSecretChanged() {
            if (authenticator.promptForSecret) {
                nizhoWait.end();
            }
            nizhoPassword.secretPrompt();
            mainBlock.showPassword = false;
"""),
    ("""            lockScreenUi.handleMessage(authenticator.infoMessage);
""", """            if (nizhoWait.heard(authenticator.infoMessage)) {
                return;
            }
            lockScreenUi.handleMessage(authenticator.infoMessage);
"""),
    ("""        function onAboutToSuspend() {
            root.clearPassword();
""", """        function onAboutToSuspend() {
            nizhoPassword.forget();
            root.clearPassword();
"""),
    ("""            } else {
                authenticator.stopAuthenticating();
            }
""", """            } else if (!nizhoWait.waiting) { // Nizho: a wait goes on, and ends, while only the clock shows
                nizhoPassword.stopped();
                authenticator.stopAuthenticating();
            }
"""),
    ("""            interval: 1000
            running: !authenticator.unlocked && parent.uiVisible
""", """            interval: nizhoPassword.asked || nizhoWait.waiting ? 1000 : 200 // Nizho: sooner while nothing has asked yet
            running: !authenticator.unlocked && parent.uiVisible
"""),
    ("""        Connections {
            target: authenticator
            function onPamTimeoutChanged(): void {
                if (!authenticator.pamTimeout && lockScreenUi.pendingPassword.length > 0) {
                    authenticator.respond(lockScreenUi.pendingPassword);
                    lockScreenUi.pendingPassword = "";
                    mainBlock.enabled = true;
                }
            }
        }

""", ""),
    ("""                onPasswordResult: password => {
                    if (authenticator.pamTimeout) {
                        lockScreenUi.pendingPassword = password
                        mainBlock.enabled = false
                    } else {
                        authenticator.respond(password)
                    }
                }
""", """                onPasswordResult: password => nizhoPassword.submit(password)
"""),
    ("""        Keys.onPressed: event => {
            uiVisible = true;
""", """        Keys.onPressed: event => {
            if (nizhoWait.waiting) {
                nizhoPassword.tooEarly(event);
            }
            uiVisible = true;
"""),
    ("""                notificationMessage: {
""", """                notificationMessage: {
                    if (nizhoWait.waiting) {
                        return nizhoWait.line; // Nizho: alone, so that it stays on one line
                    }
"""),
    ("""            Component.onCompleted: source = wallpaper
        }
""", """            Component.onCompleted: source = wallpaper
        }

        // Nizho: the lock screen shows the same Ribbon as the desktop, and its day sky is light.
        // Darken the picture so the white clock and date stay readable (only the picture).
        Rectangle {
            anchors.fill: parent
            color: "black"
            opacity: 0.45
        }
"""),
    ("""            visible: y > 0 && config.alwaysShowClock
            anchors.horizontalCenter: parent.horizontalCenter
            y: (mainBlock.userList.y + mainStack.y)/2 - height/2
            Layout.alignment: Qt.AlignBaseline
        }
""", """            visible: y > 0 && config.alwaysShowClock
            // Nizho: while idle the time and the date stand to the left on one line, at the approved size; when
            // the password field appears the clock is above the account again, as KDE draws it (NizhoClock.qml).
            x: nizhoClock.clockX
            y: nizhoClock.clockY
            Layout.alignment: Qt.AlignBaseline
        }

        NizhoClock {
            id: nizhoClock
            clock: clock
            area: clock.parent
            idle: !lockScreenRoot.uiVisible
            passwordY: (mainBlock.userList.y + mainStack.y)/2 - clock.height/2
            duration: Kirigami.Units.longDuration
        }
"""),
]


# The password field looks at each key first. It has the keyboard also while only the clock shows.
MAIN_BLOCK_EDITS = [
    ("""            Keys.onPressed: event => {
                if (event.key === Qt.Key_Left && !text) {
""", """            Keys.onPressed: event => {
                // Nizho: with only the clock on screen, a key shows this field; some keys do nothing more.
                if (nizhoPassword.onlyWakes(event, text, sessionManager.lockScreenUiVisible)) {
                    event.accepted = true;
                    return;
                }
                if (event.key === Qt.Key_Left && !text) {
"""),
    # Off while the wait lasts: only the field and the button beside it.
    ("""            focus: true

""", """            focus: true
            enabled: !nizhoWait.waiting
            // Its own colours from the start. When it was off as it was first shown, it kept the light words of the screen.
            Kirigami.Theme.inherit: false
            Kirigami.Theme.colorSet: Kirigami.Theme.View

"""),
    ("""            cursorVisible: visible
""", """            cursorVisible: visible && enabled
"""),
    ("""            id: loginButton
""", """            id: loginButton
            enabled: !nizhoWait.waiting
"""),
]

PASSWORD = "auth        substack      password-auth\n"
WAIT = ("auth        optional      pam_nizho_lock_wait.so\n" + PASSWORD
        + "auth        optional      pam_nizho_lock_wait.so typed\n")

FILES = {"LockScreenUi.qml": EDITS, "MainBlock.qml": MAIN_BLOCK_EDITS}
# Our own parts, copied beside Plasma's files.
HELPERS = ["NizhoClock.qml", "NizhoPassword.qml", "NizhoWait.qml"]

# Names of Plasma's that the new code above uses and that are in none of the blocks. QML would not report a
# renamed one: "lockScreenUiVisible" would only be undefined, and no key would reach the password check.
NEEDS = {
    "LockScreenUi.qml": ["id: lockScreenUi", "id: lockScreenRoot", "id: mainBlock", "property bool uiVisible", "lockScreenUiVisible: lockScreenRoot.uiVisible",
                         "initialItem: MainBlock", "import org.kde.kirigami as Kirigami"],
    "MainBlock.qml": ["id: sessionManager", "property bool lockScreenUiVisible", "signal passwordResult(string password)",
                      "import org.kde.kirigami as Kirigami"],
}


def main(folder, pam, programs, module):
    texts = {}
    for name, edits in FILES.items():
        path = os.path.join(folder, name)
        try:
            text = open(path, encoding="utf-8").read()
        except OSError as error:
            sys.exit(f"nizho-lockscreen-patch: {path}: {error.strerror}")
        for need in NEEDS[name]:
            if not re.search(re.escape(need) + r"(?!\w)", text):
                sys.exit(f"nizho-lockscreen-patch: \"{need}\" not found in {path}; Plasma changed it")
        for old, new in edits:
            if text.count(old) != 1:
                sys.exit(f"nizho-lockscreen-patch: expected block not found exactly once in {path}; Plasma changed it")
            text = text.replace(old, new)
        texts[name] = text
    # With another PAM service, or a module that does not load, nothing would be counted and nobody would hear of it.
    try:
        rules = open(pam, encoding="utf-8").read()
        greeter = open(os.path.join(programs, "kscreenlocker_greet"), "rb").read()
    except OSError as error:
        sys.exit(f"nizho-lockscreen-patch: {error.filename}: {error.strerror}")
    if len(re.findall("^" + re.escape(PASSWORD), rules, re.M)) != 1 or "pam_nizho_lock_wait" in rules:
        sys.exit(f"nizho-lockscreen-patch: expected line not found exactly once in {pam}; Fedora changed it")
    if b"\0kde\0" not in greeter:
        sys.exit("nizho-lockscreen-patch: kscreenlocker checks the password in another way; Plasma changed it")
    try:
        ctypes.CDLL(module).pam_sm_authenticate
    except (OSError, AttributeError) as error:
        sys.exit(f"nizho-lockscreen-patch: the wait does not load: {error}")
    for own in HELPERS:
        helper = os.path.join(folder, own)
        shutil.copyfile(os.path.join(os.path.dirname(os.path.abspath(__file__)), own), helper)
        os.chmod(helper, 0o644)
    for name, text in texts.items():
        open(os.path.join(folder, name), "w", encoding="utf-8").write(text)
    open(pam, "w", encoding="utf-8").write(rules.replace(PASSWORD, WAIT))
    print("nizho-lockscreen-patch: applied")


if __name__ == "__main__":
    main(*sys.argv[1:])
