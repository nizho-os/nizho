import QtQuick
import Crest
import "../qml"
import "../qml/Motion.js" as Motion

// Stands in for Frame.qml around one page or one tab: `p` 1 the panel is open, 0 the tab is out. Songs change at once.
Item {
    id: frame
    property var shell
    property real p: 1
    readonly property real column: shell.look.column(p, 2 * shell.geo.openHalfW)
    readonly property real wall: p * 2 * shell.geo.openHalfW + (1 - p) * 2 * shell.geo.tabHalfW
    readonly property real from: 0
    readonly property real low: 0
    readonly property real rowShown: p
    property Song song: Song { media: frame.shell.media; cover: cover; seen: frame.p === 0 || frame.shell.wantOpen; seconds: 0.001; hurryS: 0.001; waitMs: 1; counts: frame.p > 0; lineDevicePx: 200 }
    Cover { id: cover }
    function ramp(v, a, b) { return Motion.ramp(v, a, b) }
}
