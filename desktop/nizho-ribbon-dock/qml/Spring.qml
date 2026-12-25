import QtQuick
import "Motion.js" as Motion

// One value that follows `target` along a Motion spring, frame by frame. No frames run while it is at rest.
// With reduced motion it cross-fades over Motion.REDUCED_MS instead (for a 0..1 span; spans of other sizes jump).
Item {
    id: sp
    property real target: 0
    property var preset: Motion.QUICK
    property real eps: 0.002                 // rest distance, in the value's own units
    property bool reduced: false
    property real value: target
    property bool settled: true
    visible: false
    property var st: ({ x: 0, v: 0 })           // set once at completion: a binding to target would reset it on every retarget
    Component.onCompleted: { st = { x: target, v: 0 }; value = target }

    // start from `v` at once (the first frame already shows it), then follow the target
    function jump(v) { st = { x: v, v: 0 }; value = v; settled = Math.abs(v - target) < eps }

    onTargetChanged: if (Math.abs(st.x - target) >= eps || st.v !== 0) settled = false
    FrameAnimation {
        running: !sp.settled
        onTriggered: {
            var moving = sp.reduced ? Motion.fade(sp.st, sp.target, frameTime, sp.eps) : Motion.step(sp.st, sp.target, sp.preset, frameTime, sp.eps)
            sp.value = sp.st.x
            if (!moving) sp.settled = true
        }
    }
}
