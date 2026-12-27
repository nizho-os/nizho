// A meter: a track with the filled part. frac is 0..1.
import QtQuick

Rectangle {
    id: bar

    // The Card this sits on. Named so a delegate's "host: card" reaches the card's id, not its own property.
    required property var host
    property real frac: 0
    property color fill: host.t.mark
    property int thickness: 4

    height: host.px(thickness)
    radius: height / 2
    color: host.t.track

    Rectangle {
        objectName: "fill"
        width: bar.host.px(bar.width * Math.max(0, Math.min(1, bar.frac)))
        height: bar.height
        radius: height / 2
        color: bar.fill
    }
}
