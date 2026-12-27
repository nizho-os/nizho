// A number as a 5x7 dot matrix that must fit a column (the world clock's two-city tile). Same numerals as DotNumber (its plan
// is reused), but the dot pitch is the largest WHOLE DEVICE PIXEL pitch that fits maxWidth, so at 125 % and 150 %
// the number is never wider than its column and the gap between the two cities stays what the layout says.
// (DotNumber rounds its pitch in logical pixels, which at 150 % makes a 7 px pitch 7.33 px and 183 px of digits.)
import QtQuick

DotCells {
    id: num

    property string value
    property color fg: "#0A0A0A"
    property real maxWidth: 174
    // See DotNumber.narrowOne.
    property bool narrowOne: false
    // Draw every cell of the matrix, the ones not in the number in `dim`: the shape of where a number goes while
    // nothing is known (the volume tile with no output).
    property bool showUnlit: false
    property color dim: "#DFDFDF"

    DotNumber { id: ref; visible: false; value: num.value; narrowOne: num.narrowOne }

    readonly property int columns: ref.plan.columns
    readonly property int pitchDevice: Math.max(2, Math.floor(maxWidth * dpr / Math.max(1, columns) + 0.000001))
    // A dot is 5/6 of its pitch (DotNumber's 5/12 radius), and always leaves at least one device pixel between dots.
    readonly property int diameterDevice: Math.max(1, Math.min(pitchDevice - 1, Math.round(pitchDevice * 10 / 12)))

    implicitWidth: columns * pitchDevice / dpr
    implicitHeight: 7 * pitchDevice / dpr

    Accessible.role: Accessible.StaticText
    Accessible.name: value

    colors: ({ fg: fg, dim: dim })
    dots: {
        var out = [], d = diameterDevice / dpr, off = Math.floor((pitchDevice - diameterDevice) / 2)
        if (showUnlit) {
            var lit = {}
            for (var k = 0; k < ref.plan.cells.length; k++)
                lit[ref.plan.cells[k].x + "," + ref.plan.cells[k].y] = true
            for (var u = 0; u < ref.plan.all.length; u++) {
                var c0 = ref.plan.all[u]
                if (!lit[c0.x + "," + c0.y])
                    out.push({ x: (c0.x * pitchDevice + off) / dpr + d / 2, y: (c0.y * pitchDevice + off) / dpr + d / 2, d: d, c: "dim" })
            }
        }
        for (var n = 0; n < ref.plan.cells.length; n++) {
            var cell = ref.plan.cells[n]
            out.push({ x: (cell.x * pitchDevice + off) / dpr + d / 2, y: (cell.y * pitchDevice + off) / dpr + d / 2, d: d, c: "fg" })
        }
        return out
    }
}
