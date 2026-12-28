import QtQuick
import QtTest
import "../qml/Contour.js" as C
import "../qml/looks/nizho"

// Idle Crest must draw nothing. Flat idle (td 0, p 0) collapses the outline to a line along y = 0;
// the 1 px edge stroke used to draw it as a thin dark line just under the bar, over the whole width
// of the (mapped, input-less) window. (Checked on the scene: grabbing pixels does not work with the
// offscreen platform, which does not draw Shapes.)
TestCase {
    id: tc
    name: "Frame"
    visible: true
    when: windowShown
    width: 368
    height: 34

    Look { id: lk }

    QtObject {
        id: shell
        readonly property var look: lk
        readonly property var geo: lk.geo
        property real dpr: 1
        property real td: 0
        property real p: 0
        property bool xfOn: false
        property real mainOpacity: 1
        property real oldOpacity: 0
        property bool oldOnTop: false
        readonly property var outline: C.shape(lk.geo, p, td * (1 - p) + lk.geo.openDepth * p, dpr, 184)
        readonly property var facePts: toPoints(outline.points)
        readonly property var edgePts: toPoints(C.inset(outline.points, 1 / dpr))
        property var oldFace: facePts
        property var oldEdge: edgePts
        function toPoints(pts) {
            var a = []
            for (var i = 0; i < pts.length; i++) a.push(Qt.point(pts[i].x, pts[i].y))
            return a
        }
    }

    Frame { id: frame; shell: shell; width: 368; height: 34 }

    // number of Face shapes that are drawn (visible with a non-zero opacity)
    function drawn() {
        var n = 0
        for (var i = 0; i < frame.children.length; i++) {
            var c = frame.children[i]
            if (c.preferredRendererType !== undefined && c.visible && c.opacity > 0) n++
        }
        return n
    }

    function test_flat_idle_draws_nothing() {
        shell.td = 0; shell.p = 0
        wait(50)
        compare(drawn(), 0, "flat idle must not draw the edge line")
    }

    function test_tab_draws_and_returns_to_nothing() {
        shell.td = lk.geo.tideDepth
        wait(50)
        compare(drawn(), 1, "the tab is drawn")
        shell.td = 0
        wait(50)
        compare(drawn(), 0)
    }
}
