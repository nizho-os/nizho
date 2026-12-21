/*
    One resting capture dot in the bar. It fades in when its kind starts being captured and out when it stops.
    On the screen where the overlay plays the run animation (runsHere), the dot waits for the run to arrive
    before fading in, and leaves at once (the overlay runs it back toward the webcam); it keeps its place in the
    row until the run has finished, so the bar does not shift under the animation.

    SPDX-License-Identifier: GPL-3.0-or-later
*/

import QtQuick
import org.kde.kirigami as Kirigami
import "Captures.js" as C

Rectangle {
    id: dot
    required property string kind
    property bool shown: false
    property bool runsHere: false
    property int runInMs: 320
    // Whether the dot holds its place in the row. Kept apart from `visible`, which reads false while the
    // row itself is hidden, so the row could never learn that a dot wants to show.
    property bool held: false

    width: 8; height: 8; radius: 4   // keep in step with DOT and PITCH in nizho-privacy-dots/src/motion.rs
    color: C.colour(kind, C.lightBar(Kirigami.Theme.textColor))
    visible: held
    opacity: 0

    onShownChanged: {
        if (shown) {
            hideLater.stop(); fadeOut.stop(); fadeIn.stop()
            held = true
            opacity = 0
            fadeIn.start()
        } else {
            fadeIn.stop()
            if (runsHere) {
                opacity = 0
                hideLater.interval = runInMs   // 320 ms (times slow-motion), which covers the 280 ms run-out
                hideLater.restart()
            } else {
                fadeOut.restart()
            }
        }
    }
    Component.onCompleted: if (shown) { held = true; opacity = 1 }   // already there when the bar loads: no animation

    SequentialAnimation {
        id: fadeIn
        PauseAnimation { duration: dot.runsHere ? dot.runInMs : 0 }
        // Opacity animators run on the render thread: plasmashell's one GUI thread is shared by every widget.
        OpacityAnimator { target: dot; to: 1; duration: dot.runsHere ? Kirigami.Units.shortDuration : Kirigami.Units.longDuration }
    }
    SequentialAnimation {
        id: fadeOut
        OpacityAnimator { target: dot; to: 0; duration: Kirigami.Units.longDuration }
        ScriptAction { script: dot.held = false }
    }
    Timer { id: hideLater; onTriggered: dot.held = false }
}
