// What a card shows when it has nothing to report: a tile with the widget's icon, its name and one line, laid
// out as the approved Media card with no app.
import QtQuick

Item {
    id: blank

    // Named so a delegate's "host: card" reaches the card's id, not its own property.
    required property var host
    property string icon
    property string title
    property string line
    // Medium only: what will be here.
    property string hint
    property bool small: host.size === "S"

    width: host.baseW
    height: host.baseH

    Rectangle {
        objectName: "blankTile"
        x: blank.host.px(16); y: blank.host.px(16)
        width: blank.small ? 56 : 128; height: width; radius: blank.small ? 10 : 12
        color: blank.host.t.tile
        Icon { host: blank.host; name: blank.icon; size: blank.small ? 24 : 40; tint: blank.host.t.lo
               x: blank.host.px((parent.width - size) / 2); y: x }
    }
    Label { host: blank.host; objectName: "blankTitle"; x: blank.host.px(blank.small ? 16 : 160); y: blank.host.px(blank.small ? 92 : 16)
            width: blank.small ? 128 : 160; elide: Text.ElideRight; text: blank.title }
    Label { host: blank.host; objectName: "blankLine"; kind: "caption"; x: blank.host.px(blank.small ? 16 : 160); y: blank.host.px(blank.small ? 110 : 34)
            width: blank.small ? 128 : 160; elide: Text.ElideRight; text: blank.line }
    Label { host: blank.host; visible: !blank.small; kind: "caption"; x: blank.host.px(160); y: blank.host.px(110); width: 160; height: 34
            wrapMode: Text.WordWrap; verticalAlignment: Text.AlignBottom; text: blank.hint }
}
