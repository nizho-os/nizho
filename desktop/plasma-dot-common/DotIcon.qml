// A Dot icon: a pixelarticons glyph (24 x 24 grid, see DotGlyphs.js) drawn as crisp rectangles in one colour.
// One glyph cell is `cell` logical pixels rounded to whole device pixels, so the icon is 24 cells square and never blurs.
import QtQuick

Item {
    id: icon

    property string name
    property color fg: "#0A0A0A"
    // Logical pixels per glyph cell; a whole number, drawn as whole device pixels (Dot.cellPx).
    property int cell: 2
    readonly property real unit: Dot.cellPx(cell, Screen.devicePixelRatio)

    readonly property var runs: {
        if (name.length === 0)
            return []
        var g = DotGlyphs.glyphs[name]
        if (g === undefined) {
            console.warn("DotIcon: no glyph named '" + name + "'")
            return []
        }
        return g
    }

    implicitWidth: 24 * unit
    implicitHeight: 24 * unit
    width: implicitWidth
    height: implicitHeight

    Repeater {
        model: icon.runs
        Rectangle {
            required property var modelData
            x: modelData[0] * icon.unit
            y: modelData[1] * icon.unit
            width: modelData[2] * icon.unit
            height: icon.unit
            color: icon.fg
            antialiasing: false
        }
    }
}
