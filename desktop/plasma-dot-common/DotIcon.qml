// A Dot icon: a pixelarticons glyph (24 x 24 grid, see DotGlyphs.js) drawn as crisp rectangles in one colour.
// One glyph cell is `cell` whole pixels, so the icon is cell * 24 pixels square and never blurs.
import QtQuick

Item {
    id: icon

    property string name
    property color fg: "#0A0A0A"
    // Pixels per glyph cell; whole numbers only.
    property int cell: 2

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

    implicitWidth: 24 * cell
    implicitHeight: 24 * cell
    width: implicitWidth
    height: implicitHeight

    Repeater {
        model: icon.runs
        Rectangle {
            required property var modelData
            x: modelData[0] * icon.cell
            y: modelData[1] * icon.cell
            width: modelData[2] * icon.cell
            height: icon.cell
            color: icon.fg
            antialiasing: false
        }
    }
}
