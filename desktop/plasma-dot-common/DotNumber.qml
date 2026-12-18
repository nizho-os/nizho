// A number drawn as a 5x7 dot matrix, the wall's numerals (make3.py). One numeral size: dot pitch 12, dot
// radius 5, one blank column between glyphs. Digits, ":" and "-" (shown for a missing value) and a space are
// drawn; any other character is skipped with a warning. The value is never changed to make it fit: when
// maxWidth is smaller than the natural width, the whole matrix gets the largest whole pitch that fits.
import QtQuick

Item {
    id: num

    property string value
    property color fg: "#0A0A0A"
    // Widest the numeral may be; a negative number means no limit.
    property real maxWidth: -1

    readonly property var glyphs: ({
        "0": "01110 10001 10001 10001 10001 10001 01110",
        "1": "00100 01100 00100 00100 00100 00100 01110",
        "2": "01110 10001 00001 00010 00100 01000 11111",
        "3": "11111 00010 00100 00010 00001 10001 01110",
        "4": "00010 00110 01010 10010 11111 00010 00010",
        "5": "11111 10000 11110 00001 00001 10001 01110",
        "6": "00110 01000 10000 11110 10001 10001 01110",
        "7": "11111 00001 00010 00100 01000 01000 01000",
        "8": "01110 10001 10001 01110 10001 10001 01110",
        "9": "01110 10001 10001 01111 00001 00010 01100",
        ":": "0 0 1 0 1 0 0",
        "-": "00000 00000 00000 11111 00000 00000 00000",
        " ": "000 000 000 000 000 000 000"
    })

    // Dots as cells {x, y} on the matrix grid, and the grid width in columns.
    readonly property var plan: {
        var cells = [], col = 0, glyphCount = 0
        for (var n = 0; n < value.length; n++) {
            var rows = glyphs[value[n]]
            if (rows === undefined) {
                console.warn("DotNumber: no glyph for '" + value[n] + "', skipped")
                continue
            }
            rows = rows.split(" ")
            for (var y = 0; y < rows.length; y++)
                for (var i = 0; i < rows[y].length; i++)
                    if (rows[y][i] === "1")
                        cells.push({ x: col + i, y: y })
            col += rows[0].length + 1
            glyphCount++
        }
        return { cells: cells, columns: Math.max(0, col - 1), glyphs: glyphCount }
    }
    readonly property int dotCount: plan.cells.length
    readonly property int glyphCount: plan.glyphs
    readonly property int naturalPitch: 12
    readonly property int pitch: (maxWidth > 0 && plan.columns * naturalPitch > maxWidth && plan.columns > 0)
                                 ? Math.max(1, Math.floor(maxWidth / plan.columns)) : naturalPitch
    readonly property real dotRadius: Math.round(pitch * 5 / 12)

    implicitWidth: plan.columns * pitch
    implicitHeight: 7 * pitch

    Accessible.role: Accessible.StaticText
    Accessible.name: value

    Repeater {
        model: num.plan.cells
        Rectangle {
            required property var modelData
            // Whole pixels: an odd pitch leaves half a pixel over, which goes below and right.
            x: modelData.x * num.pitch + Math.floor((num.pitch - num.dotRadius * 2) / 2)
            y: modelData.y * num.pitch + Math.floor((num.pitch - num.dotRadius * 2) / 2)
            width: num.dotRadius * 2
            height: width
            radius: num.dotRadius
            color: num.fg
        }
    }
}
