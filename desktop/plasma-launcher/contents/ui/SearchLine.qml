// Nizho's line in the launcher: on the lower edge of the search box as far as the words typed, around the box's cut
// corner and down to the app that Enter opens. It never crosses the box.
//
// SPDX-License-Identifier: GPL-3.0-or-later

import QtQuick
import QtQuick.Shapes

Shape {
    id: line
    required property Item box
    property bool wanted: true
    property real from: 0
    property real to: 0
    // Where it goes down, and how far.
    property real edge: 0
    property real end: 0
    property real cut: 6
    property color color: "black"
    readonly property real under: box.y + box.height - 1
    readonly property real bend: cut * 2

    // Drawn in screen pixels: the straight parts fill whole rows and columns.
    PixelGrid { id: grid; item: line.parent; active: line.wanted }
    readonly property int thick: grid.thick(2)
    function on(place) { return Math.round(place * grid.ratio) + (thick % 2) / 2 }

    visible: wanted
    transform: [Scale { xScale: 1 / grid.ratio; yScale: 1 / grid.ratio }, Translate { x: grid.x; y: grid.y }]
    preferredRendererType: Shape.CurveRenderer
    ShapePath {
        strokeColor: line.color
        strokeWidth: line.thick
        fillColor: "transparent"
        capStyle: ShapePath.RoundCap
        startX: line.on(line.to)
        startY: line.on(line.under)
        PathLine { x: line.on(line.edge + line.bend); y: line.on(line.under) }
        PathQuad { x: line.on(line.edge); y: line.on(line.under + line.bend); controlX: line.on(line.edge); controlY: line.on(line.under) }
        PathLine { x: line.on(line.edge); y: line.on(line.end) }
    }
}
