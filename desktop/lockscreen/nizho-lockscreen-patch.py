#!/usr/bin/python3
"""Restyle Plasma's session lock screen (Meta+L) to the Nizho design, at image build time.

While idle the clock is large, light and to the left, as on the Nizho login screen; when the password
field appears it moves back above the account, where KDE puts it. Only the clock block, its shadow and
a darkening over the wallpaper change. If Plasma's file no longer contains the exact blocks below, this exits non-zero and the image
build stops, so a changed upstream file can never ship half-patched. kscreenlocker falls back to its
built-in locker if the QML fails to load. A mistake that still loads can block unlocking, so after a
change here test sleep with the field showing, a wrong password and two screens.

It also keeps a password that was typed before the check was ready (NizhoPassword.qml, copied beside it).
"""
import os
import shutil
import sys

PATH = "/usr/share/plasma/shells/org.kde.plasma.desktop/contents/lockscreen/LockScreenUi.qml"

EDITS = [
    ("""    property string pendingPassword

""", """    // Nizho: keep a password typed before the check asks for it.
    NizhoPassword {
        id: nizhoPassword
        check: authenticator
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


def main(path=PATH):
    text = open(path, encoding="utf-8").read()
    for old, new in EDITS:
        if text.count(old) != 1:
            sys.exit(f"nizho-lockscreen-patch: expected block not found exactly once in {path}; Plasma changed it")
        text = text.replace(old, new)
    helper = os.path.join(os.path.dirname(path), "NizhoPassword.qml")
    shutil.copyfile(os.path.join(os.path.dirname(os.path.abspath(__file__)), "NizhoPassword.qml"), helper)
    os.chmod(helper, 0o644)
    open(path, "w", encoding="utf-8").write(text)
    print("nizho-lockscreen-patch: applied")


if __name__ == "__main__":
    main(*sys.argv[1:])
