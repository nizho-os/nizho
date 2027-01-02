import QtQuick

// One thing in a row of a page: it lifts 4 px under the pointer or with the keyboard, and goes back while it is held.
Item {
    id: tile
    property var shell
    readonly property var look: shell.look
    property string label                 // for a screen reader
    property real floor                   // the line it stands on
    property bool chosen: false           // it is the row's stop for the keyboard
    property bool also: false             // a button that belongs to it is under the pointer or has the keyboard
    readonly property bool ringed: activeFocus && shell.keyboardUsed
    readonly property bool lit: area.containsMouse || also || ringed
    property real lift: lit && !area.pressed && !shell.reduced ? 4 : 0
    function s(v) { return Math.round(v * shell.dpr) / shell.dpr }
    signal activated()
    signal stepped(int by)
    signal removed()
    Behavior on lift { enabled: tile.visible && !tile.shell.reduced; NumberAnimation { duration: 120; easing.type: Easing.OutCubic } }
    y: s(floor) - height - s(lift)

    activeFocusOnTab: chosen || activeFocus
    Accessible.role: Accessible.Button
    Accessible.name: label
    Accessible.focusable: true
    Accessible.focused: activeFocus
    Accessible.onPressAction: tile.activated()
    Keys.onPressed: (e) => {
        if ([Qt.Key_Return, Qt.Key_Enter, Qt.Key_Space].indexOf(e.key) >= 0) tile.activated()
        else if (e.key === Qt.Key_Left || e.key === Qt.Key_Right) tile.stepped(e.key === Qt.Key_Right ? 1 : -1)
        else if (e.key === Qt.Key_Delete) tile.removed()
        else return
        e.accepted = true
    }
    // the ring: ink, 2 px wide, 2 px away
    Rect {
        shell: tile.shell
        visible: tile.ringed
        anchors.fill: parent; anchors.margins: -4
        color: "transparent"
        rim: 2; rimColor: tile.look.ink
    }
    MouseArea {
        id: area
        z: 1
        anchors.fill: parent
        hoverEnabled: true
        onClicked: { tile.shell.keyboardUsed = false; tile.activated() }
    }
}
