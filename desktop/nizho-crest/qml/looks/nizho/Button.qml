import QtQuick

// A control of the Nizho look: an icon or a short text. It works by pointer and by keyboard and
// has a name and a role for screen readers.
Item {
    id: button
    property var shell
    property string label          // what a screen reader says
    property string path           // Phosphor path, or
    property string text           // a short text
    property real iconSize: 20
    property bool current: false
    readonly property real implicitTextWidth: words.implicitWidth
    signal activated()
    readonly property var look: shell.look

    activeFocusOnTab: true   // Qt leaves hidden and disabled controls out of the chain by itself
    Accessible.role: Accessible.Button
    Accessible.name: label
    Accessible.focusable: true
    Accessible.focused: activeFocus
    Accessible.onPressAction: button.activated()
    Keys.onReturnPressed: button.activated()
    Keys.onEnterPressed: button.activated()
    Keys.onSpacePressed: button.activated()

    Rectangle {
        anchors.fill: parent
        radius: 8
        color: button.current ? button.look.ink : area.containsMouse || button.text !== "" ? button.look.hover : button.look.face
        border.width: button.activeFocus && button.shell.keyboardUsed ? 2 : 0
        border.color: button.look.accent
    }
    Icon {
        visible: button.path !== ""
        x: Math.round((button.width - size) / 2 * button.shell.dpr) / button.shell.dpr
        y: Math.round((button.height - size) / 2 * button.shell.dpr) / button.shell.dpr
        size: button.iconSize
        path: button.path
        color: button.look.ink
    }
    Text {
        id: words
        visible: button.text !== ""
        anchors.fill: parent
        anchors.leftMargin: 8
        anchors.rightMargin: 8
        horizontalAlignment: Text.AlignHCenter
        verticalAlignment: Text.AlignVCenter
        textFormat: Text.PlainText
        elide: Text.ElideRight
        maximumLineCount: 1
        text: button.text
        color: button.current ? button.look.face : button.look.ink
        font.pixelSize: 13
    }
    MouseArea {
        id: area
        anchors.fill: parent
        hoverEnabled: true
        onClicked: { button.shell.keyboardUsed = false; button.activated() }
        // resting on a control must not open the panel under the pointer
        property bool held: false
        function hold(on) { if (on !== held) { held = on; button.shell.overControls += on ? 1 : -1 } }
        onContainsMouseChanged: hold(containsMouse)
        Component.onDestruction: hold(false)
    }
    onVisibleChanged: if (!visible) area.hold(false)
}
