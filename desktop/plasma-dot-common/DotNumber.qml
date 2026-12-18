// A number in the Nizho Dot font with an optional small unit after it.
import QtQuick
import org.nizho.dot

Row {
    id: num

    property string value
    property string unit
    property color fg: "#111111"
    property real size: Dot.dotMid

    spacing: 2

    Text {
        text: num.value
        color: num.fg
        font.family: Dot.numberFont
        font.pixelSize: num.size
    }
    Text {
        visible: num.unit.length > 0
        text: num.unit
        color: num.fg
        font.family: Dot.labelFont
        font.capitalization: Font.AllUppercase
        font.pixelSize: Dot.captionSize
        topPadding: Math.max(0, (num.size - Dot.captionSize) * 0.7)
    }
}
