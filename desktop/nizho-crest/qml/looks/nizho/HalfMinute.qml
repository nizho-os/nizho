import QtQuick
import QtQuick.Shapes

// A number of the last half minute as a line, one point a second, now at the right edge. For the first five seconds
// there is only the base line.
Item {
    id: graph
    property var shell
    readonly property var look: shell.look
    property var values: []       // oldest first
    property real most: 1         // the value at the upper edge
    readonly property int seconds: 30
    readonly property var points: {
        var v = (values || []).slice(-seconds - 1), out = []
        if (v.length < 6) return out
        for (var i = 0; i < v.length; i++)
            out.push(Qt.point(width * (1 - (v.length - 1 - i) / seconds), base - 1 - (base - 2) * Math.max(0, Math.min(1, v[i] / most))))
        return out
    }
    readonly property real base: height - 1 / shell.dpr
    Shape {
        anchors.fill: parent
        visible: graph.points.length > 0
        preferredRendererType: Shape.CurveRenderer
        ShapePath {
            strokeWidth: -1; fillColor: graph.look.blend(0.09)
            PathPolyline { path: graph.points.length ? [Qt.point(graph.points[0].x, graph.base)].concat(graph.points, [Qt.point(graph.width, graph.base)]) : [] }
        }
        ShapePath {
            strokeWidth: 2; strokeColor: graph.look.ink2; fillColor: "transparent"
            joinStyle: ShapePath.RoundJoin; capStyle: ShapePath.FlatCap
            PathPolyline { path: graph.points }
        }
    }
    Rect { shell: graph.shell; y: graph.base; width: graph.width; height: 1 / graph.shell.dpr; color: graph.look.rail }
    component Words: Text { y: Math.round((graph.height + 4) * graph.shell.dpr) / graph.shell.dpr; textFormat: Text.PlainText; color: graph.look.ink2; font.pixelSize: graph.shell.small ? 12 : 11 }
    Words { text: graph.seconds + " s ago" }
    Words { x: Math.round((graph.width - width) * graph.shell.dpr) / graph.shell.dpr; text: "Now" }
}
