// A row of dots for a level or progress, as on the wall: pitch 12, radius 4, `on` dots lit. Display only.
// `on` is clamped to 0..count; callers round it themselves.
import QtQuick

Item {
    id: bar

    property int count: 0
    property real on: 0
    property color fg: "#0A0A0A"
    property color dim: "#210A0A0A"

    readonly property int pitch: 12
    readonly property int dotRadius: 4
    readonly property real lit: Math.max(0, Math.min(count, on))

    implicitWidth: Math.max(0, (count - 1) * pitch + dotRadius * 2)
    implicitHeight: dotRadius * 2
    width: implicitWidth
    height: implicitHeight

    Accessible.role: Accessible.ProgressBar
    Accessible.name: lit + " / " + count
    Accessible.description: lit + " of " + count

    Repeater {
        model: Math.max(0, bar.count)
        Rectangle {
            required property int index
            x: index * bar.pitch
            width: bar.dotRadius * 2
            height: width
            radius: bar.dotRadius
            color: index < bar.lit ? bar.fg : bar.dim
        }
    }
}
