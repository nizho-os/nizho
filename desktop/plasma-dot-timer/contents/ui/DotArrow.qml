// A dot-matrix arrow head, 5 dots wide and 3 high (pitch 8, dot 6): the up/down arrows of the focus timer. Display only.
import QtQuick
import org.nizho.dot

DotCells {
    id: arrow

    property bool up: true
    property color fg: "#0A0A0A"

    readonly property int pitchDevice: Math.max(1, Math.round(8 * dpr))
    readonly property int diameterDevice: Math.max(1, Math.min(pitchDevice - 1, Math.round(6 * dpr)))
    implicitWidth: (4 * pitchDevice + diameterDevice) / dpr
    implicitHeight: (2 * pitchDevice + diameterDevice) / dpr
    width: implicitWidth
    height: implicitHeight

    colors: ({ fg: fg })
    dots: {
        var rows = up ? ["00100", "01110", "11111"] : ["11111", "01110", "00100"]
        var out = [], d = diameterDevice / dpr
        for (var y = 0; y < 3; y++)
            for (var x = 0; x < 5; x++)
                if (rows[y][x] === "1")
                    out.push({ x: x * pitchDevice / dpr + d / 2, y: y * pitchDevice / dpr + d / 2, d: d, c: "fg" })
        return out
    }
}
