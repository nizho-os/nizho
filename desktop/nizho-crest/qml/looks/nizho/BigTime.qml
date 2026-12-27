import QtQuick

// The time in large figures, as large as `room` lets it be, "am" or "pm" small beside them. `base` is the line the
// figures stand on.
Item {
    id: big
    property var shell
    property var clock
    property real room: 400
    property int size: 136
    property real spacing: -4
    property real base: 126
    readonly property var look: shell.look
    function s(v) { return Math.round(v * shell.dpr) / shell.dpr }
    readonly property int halfSize: Math.max(13, Math.round(size / 6))
    TextMetrics { id: ruler; text: big.clock.figures; font.family: big.look.serif; font.pixelSize: big.size; font.letterSpacing: big.spacing; font.features: { "lnum": 1, "tnum": 1 } }
    TextMetrics { id: halfRuler; text: big.clock.half; font.family: big.look.serif; font.pixelSize: big.halfSize }
    readonly property real beside: clock.half === "" ? 0 : halfRuler.advanceWidth + 8
    readonly property int fit: Math.min(size, Math.floor(size * (room - beside) / Math.max(1, ruler.advanceWidth)))
    width: s(figures.width + beside); height: s(base + 0.3 * fit)
    Accessible.role: Accessible.StaticText
    Accessible.name: clock.time
    Text {
        id: figures
        y: big.s(big.base - baselineOffset)
        textFormat: Text.PlainText
        text: big.clock.figures
        color: big.look.ink
        font.family: big.look.serif
        font.pixelSize: big.fit
        font.letterSpacing: big.spacing * big.fit / big.size
        font.features: { "lnum": 1, "tnum": 1 }
        Accessible.ignored: true
    }
    Text {
        visible: big.clock.half !== ""
        x: big.s(figures.width + 8); y: big.s(big.base - baselineOffset)
        textFormat: Text.PlainText
        text: big.clock.half
        color: big.look.ink2
        font.family: big.look.serif
        font.pixelSize: big.halfSize
        Accessible.ignored: true
    }
}
