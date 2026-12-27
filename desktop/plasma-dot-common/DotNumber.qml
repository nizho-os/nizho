// A number drawn as a 5x7 dot matrix, the wall's numerals (make3.py). One numeral size: dot pitch 12, dot
// radius 5, one blank column between glyphs. Digits, ":" and "-" (shown for a missing value) and a space are
// drawn; any other character is skipped with a warning. The value is never changed to make it fit: when
// maxWidth is smaller than the natural width, the whole matrix gets the largest whole pitch that fits.
import QtQuick

DotCells {
    id: num

    property string value
    property color fg: "#0A0A0A"
    // A leading "1" drawn three columns wide (a flag and a foot) instead of five, so three digits ("100") fit a 1 x 1
    // tile at pitch 10. Used by the volume tile above 99 %.
    property bool narrowOne: false
    // Widest the numeral may be; a negative number means no limit.
    property real maxWidth: -1

    readonly property var glyphs: ({
        "0": "01110 10001 10001 10001 10001 10001 01110",
        "1": "00100 01100 00100 00100 00100 00100 01110",
        "1n": "010 110 010 010 010 010 111",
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
        var cells = [], all = [], col = 0, glyphCount = 0
        for (var n = 0; n < value.length; n++) {
            var rows = glyphs[(narrowOne && n === 0 && value[n] === "1") ? "1n" : value[n]]
            if (rows === undefined) {
                console.warn("DotNumber: no glyph for '" + value[n] + "', skipped")
                continue
            }
            rows = rows.split(" ")
            for (var y = 0; y < rows.length; y++)
                for (var i = 0; i < rows[y].length; i++) {
                    all.push({ x: col + i, y: y })
                    if (rows[y][i] === "1")
                        cells.push({ x: col + i, y: y })
                }
            col += rows[0].length + 1
            glyphCount++
        }
        return { cells: cells, all: all, columns: Math.max(0, col - 1), glyphs: glyphCount }
    }
    readonly property int dotCount: plan.cells.length
    readonly property int glyphCount: plan.glyphs
    readonly property int naturalPitch: 12
    readonly property int pitch: (maxWidth > 0 && plan.columns * naturalPitch > maxWidth && plan.columns > 0)
                                 ? Math.max(1, Math.floor(maxWidth / plan.columns)) : naturalPitch
    readonly property real dotRadius: Math.round(pitch * 5 / 12)

    // Everything is laid out in whole device pixels: the pitch and the dot diameter are rounded at the screen's
    // scale (at 1.25x: pitch 15, diameter 12 for a 12 / 10 logical px dot), then converted back.
    readonly property int pitchDevice: Math.max(1, Math.round(pitch * dpr))
    readonly property int diameterDevice: Math.max(1, Math.min(pitchDevice, 2 * Math.round(dotRadius * dpr)))

    implicitWidth: plan.columns * pitchDevice / dpr
    implicitHeight: 7 * pitchDevice / dpr

    Accessible.role: Accessible.StaticText
    Accessible.name: value

    colors: ({ fg: fg })
    // Each cell of the matrix as a dot, centred in its pitch box.
    dots: {
        var out = [], d = diameterDevice / dpr
        for (var n = 0; n < plan.cells.length; n++) {
            var cell = plan.cells[n]
            out.push({ x: (cell.x * pitchDevice + Math.floor((pitchDevice - diameterDevice) / 2)) / dpr + d / 2,
                       y: (cell.y * pitchDevice + Math.floor((pitchDevice - diameterDevice) / 2)) / dpr + d / 2,
                       d: d, c: "fg" })
        }
        return out
    }
}
