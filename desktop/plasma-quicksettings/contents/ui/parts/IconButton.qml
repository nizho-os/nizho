// A round 40 px button with only an icon. Its name shows beside it under the pointer or the keyboard.
//
// SPDX-License-Identifier: GPL-3.0-or-later

import QtQuick

Press {
    id: button
    required property Theme t
    property string iconName

    implicitWidth: 40
    implicitHeight: 40

    Rectangle { anchors.fill: parent; radius: 20; color: button.hovered || button.down ? button.t.btn : "transparent" }
    Icon { anchors.centerIn: parent; name: button.iconName; size: 20; color: button.t.hi }
    FocusRing { t: button.t; radius: 20; visible: button.visualFocus }
    Rectangle {
        visible: button.hovered || button.visualFocus
        anchors { right: parent.left; rightMargin: 4; verticalCenter: parent.verticalCenter }
        z: 3
        width: tip.width + 16
        height: 24
        radius: 6
        color: button.t.hi
        Label { id: tip; anchors.centerIn: parent; px: 12; text: button.label; color: button.t.bg }
    }
}
