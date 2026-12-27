// A round button with one icon.
import QtQuick

Item {
    id: btn

    required property var host
    property string icon
    property int size: 32
    property int iconSize: 16
    // False draws only the icon, with no circle behind it until the pointer is on it.
    property bool filled: true
    property alias label: btn.spoken
    property string spoken
    signal activated()

    width: size
    height: size
    activeFocusOnTab: enabled
    Accessible.role: Accessible.Button
    Accessible.name: spoken
    Accessible.onPressAction: activated()
    Keys.onSpacePressed: activated()
    Keys.onReturnPressed: activated()
    Keys.onEnterPressed: activated()

    Rectangle {
        objectName: "ring"
        visible: btn.activeFocus
        anchors.fill: parent
        anchors.margins: -btn.host.px(2)
        radius: width / 2
        color: "transparent"
        border.width: btn.host.px(2)
        border.color: btn.host.t.focus
    }
    Rectangle {
        objectName: "fill"
        anchors.fill: parent
        radius: width / 2
        color: area.pressed ? btn.host.t.tilep : area.containsMouse ? btn.host.t.tileh
             : btn.filled ? btn.host.t.tile : "transparent"
    }
    Icon {
        host: btn.host
        name: btn.icon
        size: btn.iconSize
        tint: btn.enabled ? btn.host.t.hi : btn.host.t.lo
        x: btn.host.px((btn.size - size) / 2); y: x
    }
    MouseArea {
        id: area
        anchors.fill: parent
        hoverEnabled: true
        cursorShape: Qt.PointingHandCursor
        onClicked: btn.activated()
    }
}
