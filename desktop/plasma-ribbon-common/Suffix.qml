// The small grey unit after a large number ("PM", "%"): same baseline, on a whole device pixel.
import QtQuick

Text {
    id: suffix

    // The Card this sits on. Named so a delegate's "host: card" reaches the card's id, not its own property.
    required property var host
    required property Text after
    property int gap: 4
    property int size: 15

    x: host.px(after.x + after.implicitWidth + gap)
    y: host.px(after.y + after.baselineOffset - baselineOffset)
    color: host.t.lo
    font.family: "Inter"
    font.pixelSize: size
    font.weight: Font.DemiBold
    textFormat: Text.PlainText
    renderType: after.renderType
}
