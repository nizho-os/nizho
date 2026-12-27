// One value that follows `to` without overshoot (Motion.calm) and can turn round at any moment. Runs only
// while it is on its way.
import QtQuick
import "Motion.js" as Motion

QtObject {
    id: s
    property real to: 0
    property real at: 0
    property real seconds: 0.4
    property bool seen: true      // false: nobody can see it, so it lands at once
    property bool plain: false    // reduced motion: an even change in `plainMs`, for fades; places use `place`
    property real plainMs: 150
    property real frameS: 1 / 60  // one frame of the screen: the first step
    property real slow: 1
    property var vel: ({ at: 0 })
    readonly property real place: plain ? to : at

    function land() { vel.at = 0; at = to }
    function start(from) { vel.at = 0; at = from }
    function step(dt) {
        dt = dt / slow
        if (plain) {
            var d = dt * 1000 / plainMs
            at = Math.abs(to - at) <= d ? to : at + (to > at ? d : -d)
            vel.at = 0
            return
        }
        var v = Motion.calm(vel, "at", at, to, seconds, dt)
        if (Math.abs(v - to) < 0.0008 && Math.abs(vel.at) < 0.02) land()
        else at = v
    }
    onToChanged: if (!seen) land()
    onSeenChanged: if (!seen) land()
    Component.onCompleted: land()

    property bool first: true
    property FrameAnimation run: FrameAnimation {
        running: s.seen && s.at !== s.to
        onRunningChanged: if (running) s.first = true
        onTriggered: { s.step(s.first ? s.frameS : Math.min(0.033, frameTime)); s.first = false }
    }
}
