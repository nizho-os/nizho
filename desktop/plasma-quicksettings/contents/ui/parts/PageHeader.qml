// The top of a page: Back, the page's name, and room for a switch on the right.
//
// SPDX-License-Identifier: GPL-3.0-or-later

import QtQuick

Item {
    id: head
    required property Theme t
    property string title
    property string backLabel
    default property alias tail: tailRow.data
    readonly property Item backButton: back

    signal backClicked()

    implicitWidth: 408
    implicitHeight: 56

    Press {
        id: back
        // Pressed anywhere in 40 x 40; the round mark stays 32.
        x: -10
        y: 8
        width: 40
        height: 40
        label: head.backLabel
        onClicked: head.backClicked()
        Rectangle { anchors.centerIn: parent; width: 32; height: 32; radius: 16; color: back.hovered ? head.t.btn : "transparent" }
        Icon { anchors.centerIn: parent; name: "caret-left"; size: 18; color: head.t.hi }
        FocusRing { t: head.t; anchors.margins: 4; radius: 16; visible: back.visualFocus }
    }
    Label {
        x: 34
        anchors.verticalCenter: parent.verticalCenter
        width: parent.width - x - tailRow.width - 8
        px: 20
        lineHeight: 28
        font.family: "Noto Serif"
        font.weight: Font.Medium
        text: head.title
        color: head.t.hi
    }
    // One thing at the right (a switch or a button). Not a Row: a positioner places its children only when
    // the next frame is prepared, and until then the switch sits outside the page.
    Item {
        id: tailRow
        anchors { right: parent.right; rightMargin: children.length > 0 && children[0].width === 40 ? -1 : 0; verticalCenter: parent.verticalCenter }
        width: childrenRect.width
        height: childrenRect.height
    }
}
