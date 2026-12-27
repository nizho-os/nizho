// A 36 px pill button: a label, with an icon before it if one is named.
import QtQuick

Item {
    id: pill

    required property var host
    property string text
    property string icon
    signal activated()

    height: 36
    activeFocusOnTab: enabled
    Accessible.role: Accessible.Button
    Accessible.name: text
    Accessible.onPressAction: activated()
    Keys.onSpacePressed: activated()
    Keys.onReturnPressed: activated()
    Keys.onEnterPressed: activated()

    Rectangle {
        objectName: "ring"
        visible: pill.activeFocus
        anchors.fill: parent
        anchors.margins: -pill.host.px(2)
        radius: height / 2
        color: "transparent"
        border.width: pill.host.px(2)
        border.color: pill.host.t.focus
    }
    Rectangle {
        objectName: "fill"
        anchors.fill: parent
        radius: height / 2
        color: area.pressed ? pill.host.t.tilep : area.containsMouse ? pill.host.t.tileh : pill.host.t.tile
    }
    Icon { host: pill.host; visible: name !== ""; name: pill.icon; x: pill.host.px(12); y: pill.host.px(10) }
    Label {
        host: pill.host
        kind: "body"
        x: pill.icon !== "" ? pill.host.px(34) : 0
        y: pill.host.px(10)
        width: pill.icon !== "" ? pill.width - x - 2 : pill.width
        horizontalAlignment: pill.icon !== "" ? Text.AlignLeft : Text.AlignHCenter
        elide: Text.ElideRight
        text: pill.text
    }
    MouseArea {
        id: area
        anchors.fill: parent
        hoverEnabled: true
        cursorShape: Qt.PointingHandCursor
        onClicked: pill.activated()
    }
}
