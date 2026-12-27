// Power mode: a list (small) or three tiles (medium). The marked mode is the one Plasma reports as active;
// choosing another only asks for it.
import QtQuick

Card {
    id: card

    // [{ id, name, icon }]
    property var modes: []
    property string active
    property bool usable: true
    // What is out of the ordinary ("Performance limited: running hot"), "" when nothing is.
    property string notice
    // A mode that cannot be chosen now.
    property string blocked
    property var tr: function (s, a, b) { return String(s).replace("%1", a).replace("%2", b) }
    signal chosen(string id)

    readonly property bool small: size === "S"
    focusRing: false

    function choose(id) {
        if (usable && id !== blocked && id !== active)
            chosen(id)
    }

    // The title; on the small card a notice takes its place, as there is no line to spare.
    Label { host: card; objectName: "title"; visible: !card.small || (card.usable && card.notice === "")
            x: card.px(16); y: card.px(16); text: card.tr("Power mode") }
    Label { host: card; objectName: "smallNotice"; kind: "caption"
            visible: card.small && card.usable && card.notice !== ""
            x: card.px(16); y: card.px(8); width: 128; height: 32; wrapMode: Text.WordWrap
            maximumLineCount: 2; elide: Text.ElideRight; text: card.notice }
    Blank { host: card; objectName: "smallUnavailable"; visible: card.small && !card.usable; icon: "gauge"
            title: card.tr("Power mode"); line: card.tr("Not available here") }

    Repeater {
        model: card.small && !card.usable ? [] : card.modes

        Item {
            id: mode
            required property var modelData
            required property int index
            readonly property bool selected: card.usable && modelData.id === card.active
            readonly property bool enabledMode: card.usable && modelData.id !== card.blocked
            readonly property bool hot: enabledMode && area.containsMouse
            readonly property bool down: enabledMode && area.pressed
            readonly property bool raised: selected || hot || down
            objectName: "mode-" + modelData.id
            x: card.px(card.small ? 8 : 16 + index * 103)
            y: card.px(card.small ? 44 + index * 32 : 44)
            width: card.small ? 144 : 98
            height: card.small ? 30 : 68
            activeFocusOnTab: enabledMode

            Accessible.role: Accessible.RadioButton
            Accessible.name: modelData.name
            Accessible.checkable: true
            Accessible.checked: selected
            Accessible.onPressAction: card.choose(modelData.id)
            Keys.onSpacePressed: card.choose(modelData.id)
            Keys.onReturnPressed: card.choose(modelData.id)
            Keys.onEnterPressed: card.choose(modelData.id)

            Rectangle {
                objectName: "ring"
                visible: mode.activeFocus
                anchors.fill: parent
                anchors.margins: -card.px(2)
                radius: (card.small ? 8 : 12) + 2
                color: "transparent"
                border.width: card.px(2)
                border.color: card.t.focus
            }
            Rectangle {
                objectName: "fill"
                anchors.fill: parent
                radius: card.small ? 8 : 12
                color: mode.down ? card.t.tilep : mode.hot && !mode.selected ? card.t.tileh
                     : mode.selected ? card.t.sel : "transparent"
                border.width: !card.small && !mode.raised ? card.px(1) : 0
                border.color: card.t.sep
            }
            // Small: bar, icon and name in a row.
            Rectangle {
                objectName: "selectionBar"
                visible: card.small && mode.selected
                x: card.px(3); y: card.px(8); width: card.px(3); height: 14; radius: 2
                color: card.t.mark
            }
            Icon {
                host: card
                name: mode.modelData.icon
                size: card.small ? 16 : 20
                x: card.px(card.small ? 12 : 39); y: card.px(card.small ? 7 : 10)
                tint: mode.selected || (!card.small && mode.hot) ? card.t.hi : card.t.lo
            }
            Label {
                objectName: "name"
                host: card
                kind: "body"
                x: card.small ? card.px(36) : 0
                y: card.px(card.small ? 7 : 36)
                width: card.small ? 104 : mode.width
                horizontalAlignment: card.small ? Text.AlignLeft : Text.AlignHCenter
                elide: Text.ElideRight
                color: mode.raised ? card.t.hi : card.t.lo
                text: mode.modelData.name
            }
            Rectangle {
                objectName: "underline"
                visible: !card.small && mode.selected
                x: card.px(41); y: card.px(60); width: 16; height: card.px(3); radius: 2
                color: card.t.mark
            }
            MouseArea {
                id: area
                anchors.fill: parent
                hoverEnabled: true
                enabled: mode.enabledMode
                cursorShape: enabled ? Qt.PointingHandCursor : Qt.ArrowCursor
                onClicked: card.choose(mode.modelData.id)
            }
        }
    }
    Label { host: card; objectName: "footer"; kind: "caption"; visible: !card.small; x: card.px(16); y: card.px(128)
            width: 304; elide: Text.ElideRight
            text: card.notice !== "" ? card.notice : card.tr("Click a mode to switch") }
}
