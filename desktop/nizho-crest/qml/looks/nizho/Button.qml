import QtQuick
import "../.."

// A control of the Nizho look: an icon or a short text. It works by pointer and by keyboard and
// has a name and a role for screen readers.
Item {
    id: button
    property var shell
    property string label          // what a screen reader says
    property string path           // Phosphor path, or
    property string text           // a short text
    property real q: -1            // 0 .. 1: play and pause in one place (PlayPause.qml)
    property real iconSize: 20
    property color iconColor: look.ink
    property bool current: false
    property real radius: 8
    property real fontSize: 13
    property int weight: Font.Normal
    property color fill: text !== "" ? look.hover : look.face      // at rest
    property color inkColor: look.ink                              // of the text
    readonly property real implicitTextWidth: words.implicitWidth
    readonly property bool over: area.containsMouse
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

    // held down: the icon is a little smaller, and comes back when it acts
    Spring {
        id: pressing
        to: area.pressed && area.containsMouse ? 1 : 0
        seconds: button.look.timing.pressS
        seen: button.visible && !button.shell.reduced
        frameS: button.shell.frameS || 1 / 60
        slow: button.shell.slow || 1
    }
    readonly property real grown: 1 - 0.1 * pressing.at

    Rect {
        shell: button.shell
        anchors.fill: parent
        radius: button.radius
        color: button.current ? button.look.ink : area.containsMouse && button.fill === button.look.face ? button.look.hover : button.fill
        rim: button.activeFocus && button.shell.keyboardUsed ? 2 : 0
        rimColor: button.look.accent
    }
    Icon {
        shell: button.shell
        visible: button.path !== ""
        x: Math.round((button.width - size) / 2 * button.shell.dpr) / button.shell.dpr
        y: Math.round((button.height - size) / 2 * button.shell.dpr) / button.shell.dpr
        size: button.iconSize
        scale: button.grown
        path: button.path
        color: area.containsMouse && !button.current ? button.look.ink : button.iconColor
    }
    PlayPause {
        shell: button.shell
        visible: button.q >= 0
        x: Math.round(button.width / 2 * button.shell.dpr) / button.shell.dpr
        y: Math.round(button.height / 2 * button.shell.dpr) / button.shell.dpr
        q: button.q
        size: button.iconSize
        grown: button.grown
        still: !!button.shell.reduced
        color: button.iconColor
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
        color: button.current ? button.look.face : area.containsMouse ? button.look.ink : button.inkColor
        font.pixelSize: button.fontSize
        font.weight: button.weight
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
