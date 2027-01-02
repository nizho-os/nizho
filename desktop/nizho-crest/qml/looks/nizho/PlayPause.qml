import QtQuick
import "Icons.js" as Icons
import "../../Motion.js" as Motion

// Pause and play in one place: one goes as the other comes. `q` 0 play .. 1 pause.
Item {
    id: both
    property var shell
    property real q: 1
    property real size: 14
    property color color
    property real grown: 1       // of the size: smaller while a button is held
    property bool still: false   // reduced motion: they only fade
    component One: Icon {
        shell: both.shell
        required property real share
        readonly property real part: Motion.ramp(share, 0.4, 0.9)
        x: -both.size / 2; y: -both.size / 2
        size: both.size
        color: both.color
        scale: both.grown * (both.still ? 1 : 0.8 + 0.2 * Motion.ramp(share, 0.4, 1))
        opacity: both.still ? share : part
        visible: opacity > 0.003
    }
    One { path: Icons.pause; share: both.q }
    One { path: Icons.play; share: 1 - both.q }
}
