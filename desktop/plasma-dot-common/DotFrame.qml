// The frame of a Dot widget: lays its content out at the widget wall's size for cols x rows tiles and
// scales it to fit, so a tile keeps its shape and spacing at any size. A size with the wrong proportions
// leaves transparent margins; it never stretches the tile.
import QtQuick
import QtQuick.Layouts

Item {
    id: frame

    property int cols: 1
    property int rows: 1
    readonly property real baseW: Dot.frameSize(cols, rows).w
    readonly property real baseH: Dot.frameSize(cols, rows).h
    // Content is drawn in the base size, then scaled by s.
    readonly property real s: Math.min(width / baseW, height / baseH)
    readonly property bool isDotFrame: true
    default property alias content: canvas.data

    implicitWidth: baseW
    implicitHeight: baseH
    Layout.preferredWidth: baseW
    Layout.preferredHeight: baseH
    Layout.minimumWidth: baseW * 0.75
    Layout.minimumHeight: baseH * 0.75

    Item {
        id: canvas
        width: frame.baseW
        height: frame.baseH
        anchors.centerIn: parent
        scale: frame.s
    }
}
