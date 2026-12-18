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

    // Whole device pixels at any display factor; the pitch and the diameter are rounded there.
    readonly property real dpr: Screen.devicePixelRatio
    readonly property int pitchDevice: Math.max(1, Math.round(pitch * dpr))
    readonly property int diameterDevice: Math.max(1, Math.min(pitchDevice, 2 * Math.round(dotRadius * dpr)))

    implicitWidth: Math.max(0, (count - 1) * pitchDevice + diameterDevice) / dpr
    implicitHeight: diameterDevice / dpr
    width: implicitWidth
    height: implicitHeight

    Accessible.role: Accessible.ProgressBar
    Accessible.name: lit + " / " + count
    Accessible.description: lit + " of " + count

    Repeater {
        model: Math.max(0, bar.count)
        Rectangle {
            required property int index
            x: (index * bar.pitchDevice + 0.002) / bar.dpr
            y: 0.002 / bar.dpr
            width: bar.diameterDevice / bar.dpr
            height: width
            radius: width / 2
            color: index < bar.lit ? bar.fg : bar.dim
        }
    }
}
