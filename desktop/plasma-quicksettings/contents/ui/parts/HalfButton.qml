// Half of the shared row: an icon, a name and a short note.
//
// SPDX-License-Identifier: GPL-3.0-or-later

import QtQuick

Press {
    id: half
    required property Theme t
    property string iconName
    property string title
    property string note

    implicitWidth: 200
    implicitHeight: 44
    label: note === "" ? title : title + ", " + note

    Rectangle { anchors.fill: parent; radius: 8; color: half.t.tile }
    Icon { x: 16; anchors.verticalCenter: parent.verticalCenter; name: half.iconName; size: 20; color: half.t.hi }
    Label {
        x: 50
        anchors.verticalCenter: parent.verticalCenter
        width: parent.width - x - 14 - (noteText.visible ? noteText.width + 14 : 0)
        text: half.title
        font.weight: Font.Medium
        color: half.t.hi
    }
    Label {
        id: noteText
        visible: text !== ""
        anchors { right: parent.right; rightMargin: 14; verticalCenter: parent.verticalCenter }
        px: 12
        text: half.note
        color: half.t.lo
    }
    FocusRing { t: half.t; visible: half.visualFocus }
}
