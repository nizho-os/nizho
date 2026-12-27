// Quick toggles: four switches, as icons (small) or with their names and states (medium). A tile is shown as on
// only while the system reports it on.
import QtQuick

Card {
    id: card

    // [{ id, name, icon, sub, on, available, failed }]
    property var switches: []
    property var tr: function (s, a, b) { return String(s).replace("%1", a).replace("%2", b) }
    signal toggled(string id)

    readonly property bool small: size === "S"
    focusRing: false

    Repeater {
        model: Math.min(4, card.switches.length)

        Item {
            id: tile
            required property int index
            readonly property var s: card.switches[index]
            readonly property string mood: !s.available ? "" : area.pressed ? "p" : area.containsMouse ? "h" : ""
            objectName: "switch-" + s.id
            x: card.px(16 + (index % 2) * (card.small ? 68 : 156))
            y: card.px(16 + Math.floor(index / 2) * 68)
            width: card.small ? 60 : 148
            height: 60
            activeFocusOnTab: s.available
            Accessible.role: Accessible.CheckBox
            Accessible.name: s.name + ": " + s.sub
            Accessible.checkable: true
            Accessible.checked: s.on
            Accessible.onPressAction: tile.press()
            Accessible.onToggleAction: tile.press()
            Keys.onSpacePressed: press()
            Keys.onReturnPressed: press()
            Keys.onEnterPressed: press()
            function press() { if (s.available) card.toggled(s.id) }

            Rectangle {
                objectName: "ring"
                visible: tile.activeFocus
                anchors.fill: parent
                anchors.margins: -card.px(4)
                radius: 18
                color: "transparent"
                border.width: card.px(2)
                border.color: card.t.focus
            }
            Rectangle {
                objectName: "fill"
                anchors.fill: parent
                radius: 14
                color: tile.s.on ? (tile.mood === "p" ? card.t.onp : tile.mood === "h" ? card.t.onh : card.t.on)
                                 : (tile.mood === "p" ? card.t.tilep : tile.mood === "h" ? card.t.tileh : card.t.tile)
                border.width: tile.s.failed ? card.px(2) : 0
                border.color: card.t.danger
            }
            Icon {
                host: card
                name: tile.s.icon
                size: card.small ? 24 : 20
                tint: !tile.s.available ? card.t.lo : tile.s.on ? card.t.onfg : card.t.hi
                x: card.px(card.small ? 18 : 12); y: card.px(card.small ? 18 : 20)
            }
            Label { host: card; visible: !card.small; x: card.px(42); y: card.px(13); width: 100; elide: Text.ElideRight
                    text: tile.s.name }
            Label { host: card; objectName: "sub"; visible: !card.small; kind: "caption"; x: card.px(42); y: card.px(31)
                    width: 100; elide: Text.ElideRight
                    color: tile.s.failed ? card.t.danger : card.t.lo
                    text: tile.s.failed ? card.tr("Could not switch") : tile.s.sub }
            MouseArea {
                id: area
                anchors.fill: parent
                hoverEnabled: true
                enabled: tile.s.available
                cursorShape: enabled ? Qt.PointingHandCursor : Qt.ArrowCursor
                onClicked: tile.press()
            }
        }
    }
}
