/*
    The ridge: one hairline whose peaks are the virtual desktops. The current
    desktop's peak carries a ring with a dot in it. Pure drawing, no Plasma
    imports, so it can be previewed on its own (see ../../preview/).

    SPDX-License-Identifier: GPL-3.0-or-later
*/

import QtQuick
import QtQuick.Shapes

Item {
    id: ridge

    property int count: 1
    property int current: 0            // zero-based index of the current desktop
    property color lineColor: "#8b919b"
    property color markColor: "#4db491"
    property string tooltipPrefix: ""  // unused by the drawing; kept for the host
    signal activated(int index)

    // Geometry in pixels: each desktop gets a slot; the peak is a 45-degree
    // triangle, like the peaks of the Nizho mark.
    readonly property int slot: 24
    readonly property int peak: 6
    // The drawing is 22 px tall and sits in the middle of whatever height it is given.
    readonly property int base: Math.round((height - 22) / 2) + 18

    implicitWidth: count * slot + 6
    implicitHeight: 22

    PixelGrid { id: grid; item: ridge }
    readonly property int line: grid.thick(1)

    // In screen pixels. The flat runs fill whole rows; the slopes go through the middle of the pixels.
    function ridgePoints() {
        var r = grid.ratio, flat = Math.round(base * r) + line / 2
        var side = Math.round(peak * r) + (line % 2) / 2
        var pts = [Qt.point(0, flat)]
        for (var i = 0; i < count; i++) {
            var cx = Math.round((3 + i * slot + slot / 2) * r)
            pts.push(Qt.point(cx - side, flat))
            pts.push(Qt.point(cx, flat - side))
            pts.push(Qt.point(cx + side, flat))
        }
        pts.push(Qt.point(grid.width, flat))
        return pts
    }

    Shape {
        x: grid.x
        y: grid.y
        width: grid.width
        height: grid.height
        scale: 1 / grid.ratio
        transformOrigin: Item.TopLeft
        preferredRendererType: Shape.CurveRenderer
        ShapePath {
            strokeColor: ridge.lineColor
            strokeWidth: ridge.line
            fillColor: "transparent"
            joinStyle: ShapePath.MiterJoin
            PathPolyline { path: ridge.ridgePoints() }
        }
    }

    // The marker floats just above the current peak.
    Item {
        id: marker
        width: 8
        height: 8
        x: 3 + ridge.current * ridge.slot + ridge.slot / 2 - width / 2
        y: ridge.base - ridge.peak - height - 2
        visible: ridge.current >= 0 && ridge.current < ridge.count
        Behavior on x { NumberAnimation { duration: 140; easing.type: Easing.OutCubic } }
        Rectangle {
            anchors.fill: parent
            radius: width / 2
            color: "transparent"
            border.width: 1
            border.color: ridge.markColor
        }
        Rectangle {
            width: 3
            height: 3
            radius: 1.5
            anchors.centerIn: parent
            color: ridge.markColor
        }
    }

    Repeater {
        model: ridge.count
        MouseArea {
            x: 3 + index * ridge.slot
            width: ridge.slot
            height: ridge.height
            cursorShape: Qt.PointingHandCursor
            onClicked: ridge.activated(index)
            // Keyboard and screen reader: each desktop is a button you can Tab to.
            activeFocusOnTab: true
            Accessible.role: Accessible.Button
            Accessible.name: (index === ridge.current ? qsTr("Desktop %1, current") : qsTr("Desktop %1")).arg(index + 1)
            Keys.onReturnPressed: ridge.activated(index)
            Keys.onSpacePressed: ridge.activated(index)
            Rectangle {
                anchors.fill: parent
                anchors.margins: 1
                radius: 3
                color: "transparent"
                border.width: 1
                border.color: ridge.markColor
                visible: parent.activeFocus
            }
        }
    }
}
