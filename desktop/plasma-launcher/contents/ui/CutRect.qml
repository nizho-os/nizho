/*
    A rectangle with its corners cut at 45 degrees: the shape of Nizho's
    popups (desktop/plasma-style/make-panel-svg.py), used for the launcher's search
    field, highlights and tiles.

    SPDX-License-Identifier: GPL-3.0-or-later
*/

import QtQuick
import QtQuick.Shapes

Item {
    id: rect

    property real cut: 6
    property color color: "transparent"
    property color borderColor: "transparent"
    property real borderWidth: 0

    // A border stands on whole screen pixels. The highlights and tiles without one stay where they are.
    PixelGrid { id: grid; item: rect; active: rect.borderWidth > 0 }

    Shape {
        id: shape

        readonly property bool lined: rect.borderWidth > 0
        readonly property int line: lined ? grid.thick(rect.borderWidth) : 0
        // Half the border, so the border is drawn inside the item.
        readonly property real o: line / 2
        readonly property real c: Math.min(lined ? Math.round(rect.cut * grid.ratio) : rect.cut * grid.ratio, width / 2, height / 2)

        x: lined ? grid.x : 0
        y: lined ? grid.y : 0
        width: lined ? grid.width : rect.width * grid.ratio
        height: lined ? grid.height : rect.height * grid.ratio
        scale: 1 / grid.ratio
        transformOrigin: Item.TopLeft
        preferredRendererType: Shape.CurveRenderer

        ShapePath {
            fillColor: rect.color
            strokeColor: shape.lined ? rect.borderColor : "transparent"
            strokeWidth: shape.lined ? shape.line : -1
            joinStyle: ShapePath.MiterJoin

            startX: shape.c + shape.o
            startY: shape.o
            PathLine { x: shape.width - shape.c - shape.o; y: shape.o }
            PathLine { x: shape.width - shape.o; y: shape.c + shape.o }
            PathLine { x: shape.width - shape.o; y: shape.height - shape.c - shape.o }
            PathLine { x: shape.width - shape.c - shape.o; y: shape.height - shape.o }
            PathLine { x: shape.c + shape.o; y: shape.height - shape.o }
            PathLine { x: shape.o; y: shape.height - shape.c - shape.o }
            PathLine { x: shape.o; y: shape.c + shape.o }
            PathLine { x: shape.c + shape.o; y: shape.o }
        }
    }
}
