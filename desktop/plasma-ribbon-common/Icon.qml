// A Phosphor icon in a solid colour, rasterised at the device's size.
import QtQuick
import "Icons.js" as Icons

Image {
    id: icon

    // The Card this sits on. Named so a delegate's "host: card" reaches the card's id, not its own property.
    required property var host
    property string name
    property color tint: host.t.hi
    property int size: 16

    width: size
    height: size
    sourceSize: Qt.size(Math.round(size * host.dpr * host.s), Math.round(size * host.dpr * host.s))
    retainWhileLoading: true
    source: Icons.source(name, String(tint))
}
