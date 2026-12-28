#!/usr/bin/python3
"""Restyle Plasma's session lock screen (Meta+L) to the Nizho design, at image build time.

While idle the clock is large, light and to the left, as on the Nizho login screen; when the password
field appears it moves back above the account, where KDE puts it. Only the clock block, its shadow and
a darkening over the wallpaper change. If Plasma's files no longer contain the exact blocks
and names below, this exits non-zero and nizho-part puts KDE's own lock screen back, so a changed upstream file can never ship
half-patched, and a renamed one can never keep Enter from signing in. kscreenlocker falls back to its
built-in locker if the QML fails to load. A mistake that still loads can block unlocking, so after a
change here test sleep with the field showing, a wrong password and two screens.

It also keeps a password that was typed before the check was ready (NizhoPassword.qml, copied beside it),
and with only the clock on screen a key shows the password field before the field takes the key: Space only
shows it, a character shows it and is typed. For that MainBlock.qml is edited too. Both files are checked
before either is written.
"""
import os
import re
import shutil
import sys

DIR = "/usr/share/plasma/shells/org.kde.plasma.desktop/contents/lockscreen"

EDITS = [
    ("""    property string pendingPassword

""", """    // Nizho: keep a password typed before the check asks for it.
    NizhoPassword {
        id: nizhoPassword
        check: authenticator
        onWake: lockScreenRoot.uiVisible = true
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
            nizhoPassword.secretPrompt();
            mainBlock.showPassword = false;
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
""", """            } else {
                nizhoPassword.stopped();
                authenticator.stopAuthenticating();
            }
"""),
    ("""            interval: 1000
            running: !authenticator.unlocked && parent.uiVisible
""", """            interval: nizhoPassword.asked ? 1000 : 200 // Nizho: sooner while nothing has asked yet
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
    ("""        DropShadow {
            id: clockShadow
            anchors.fill: clock
            source: clock
""", """        DropShadow {
            id: clockShadow
            anchors.fill: clock
            source: clock
            // Nizho: follow the clock's size change, or an unscaled copy shows underneath.
            scale: clock.scale
            transformOrigin: clock.transformOrigin
"""),
    ("""            visible: y > 0 && config.alwaysShowClock
            anchors.horizontalCenter: parent.horizontalCenter
            y: (mainBlock.userList.y + mainStack.y)/2 - height/2
""", """            visible: y > 0 && config.alwaysShowClock
            // Nizho: while idle the clock is large and to the left, as on the Nizho login screen; when the
            // password field appears it moves back above the account, where KDE puts it.
            x: lockScreenRoot.uiVisible ? (parent.width - width) / 2 : parent.width * 0.083
            y: lockScreenRoot.uiVisible ? (mainBlock.userList.y + mainStack.y)/2 - height/2 : parent.height * 0.27
            scale: lockScreenRoot.uiVisible ? 1 : 1.35
            transformOrigin: lockScreenRoot.uiVisible ? Item.Center : Item.TopLeft
            Behavior on x { NumberAnimation { duration: Kirigami.Units.longDuration; easing.type: Easing.OutCubic } }
            Behavior on y { NumberAnimation { duration: Kirigami.Units.longDuration; easing.type: Easing.OutCubic } }
            Behavior on scale { NumberAnimation { duration: Kirigami.Units.longDuration; easing.type: Easing.OutCubic } }
            // The time in a light weight, as on the login screen (KDE draws it DemiBold).
            Component.onCompleted: if (children.length > 0 && children[0].font) children[0].font.weight = Font.Light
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
]

FILES = {"LockScreenUi.qml": EDITS, "MainBlock.qml": MAIN_BLOCK_EDITS}

# Names of Plasma's that the new code above uses and that are in none of the blocks. QML would not report a
# renamed one: "lockScreenUiVisible" would only be undefined, and no key would reach the password check.
NEEDS = {
    "LockScreenUi.qml": ["id: lockScreenRoot", "property bool uiVisible", "lockScreenUiVisible: lockScreenRoot.uiVisible",
                         "initialItem: MainBlock", "import org.kde.kirigami as Kirigami"],
    "MainBlock.qml": ["id: sessionManager", "property bool lockScreenUiVisible", "signal passwordResult(string password)"],
}


def main(folder=DIR):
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
    helper = os.path.join(folder, "NizhoPassword.qml")
    shutil.copyfile(os.path.join(os.path.dirname(os.path.abspath(__file__)), "NizhoPassword.qml"), helper)
    os.chmod(helper, 0o644)
    for name, text in texts.items():
        open(os.path.join(folder, name), "w", encoding="utf-8").write(text)
    print("nizho-lockscreen-patch: applied")


if __name__ == "__main__":
    main(*sys.argv[1:])
