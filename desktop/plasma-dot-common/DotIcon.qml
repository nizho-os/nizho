// A Dot icon: a pixelarticons glyph (24 x 24 grid, see DotGlyphs.js) drawn as crisp rectangles in one colour.
// One glyph cell is `cell` logical pixels rounded to whole device pixels, so the icon is 24 cells square and never blurs.
import QtQuick

Item {
    id: icon

    property string name
    property color fg: "#0A0A0A"
    // Logical pixels per glyph cell; a whole number, drawn as whole device pixels (Dot.cellPx).
    property int cell: 2
    // Device pixels per glyph cell, when a caller needs the icon to fit a size (a cell is never smaller than one device pixel).
    property int cellDevice: 0
    // The scale of the window: Screen.devicePixelRatio is a whole number on Wayland (2 on a screen at 125 %).
    readonly property real dpr: Window.window ? Window.window.devicePixelRatio : 1
    readonly property int unitDevice: cellDevice > 0 ? cellDevice : Math.max(1, Math.round(cell * dpr))
    readonly property real unit: unitDevice / dpr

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

    // The box of lit cells (in cells), for a caller that wants the icon without its empty margin.
    readonly property int litX: runs.length ? Math.min.apply(null, runs.map(function (r) { return r[0] })) : 0
    readonly property int litY: runs.length ? Math.min.apply(null, runs.map(function (r) { return r[1] })) : 0
    readonly property int litW: runs.length ? Math.max.apply(null, runs.map(function (r) { return r[0] + r[2] })) - litX : 0
    readonly property int litH: runs.length ? Math.max.apply(null, runs.map(function (r) { return r[1] + 1 })) - litY : 0

    implicitWidth: 24 * unit
    implicitHeight: 24 * unit
    width: implicitWidth
    height: implicitHeight

    // Cells are drawn in a canvas of whole device pixels (scale exactly 1 / devicePixelRatio): Qt snaps a
    // Rectangle's edges to whole units of its parent, and in logical units that widens some cells by a device pixel.
    Item {
        scale: 1 / icon.dpr
        transformOrigin: Item.TopLeft
        Repeater {
            model: icon.runs
            Rectangle {
                required property var modelData
                x: modelData[0] * icon.unitDevice
                y: modelData[1] * icon.unitDevice
                width: modelData[2] * icon.unitDevice
                height: icon.unitDevice
                color: icon.fg
                antialiasing: false
            }
        }
    }
}
