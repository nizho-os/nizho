// A round 40 px button with only an icon. Its name shows beside it under the pointer or the keyboard, or above it
// where a neighbour stands at its side.
//
// SPDX-License-Identifier: GPL-3.0-or-later

import QtQuick

Press {
    id: button
    required property Theme t
    property string iconName
    property bool above: false
    // With `above`: how far the name may reach past the button on either side.
    property real roomLeft: 0
    property real roomRight: 0

    implicitWidth: 40
    implicitHeight: 40

    Rectangle { anchors.fill: parent; radius: 20; color: button.hovered || button.down ? button.t.btn : "transparent" }
    Icon { anchors.centerIn: parent; name: button.iconName; size: 20; color: button.t.hi }
    FocusRing { t: button.t; radius: 20; visible: button.visualFocus }
    Rectangle {
        visible: button.hovered || button.visualFocus
        objectName: "tip"
        x: button.above ? Math.round(Math.max(-button.roomLeft, Math.min((button.width - width) / 2, button.width + button.roomRight - width)))
                        : -width - 4
        y: button.above ? -height - 1 : (button.height - height) / 2
        z: 3
        width: tip.width + 16
        height: 24
        radius: 6
        color: button.t.hi
        Label { id: tip; anchors.centerIn: parent; width: button.above ? Math.min(Math.ceil(implicitWidth), button.width + button.roomLeft + button.roomRight - 16) : implicitWidth; px: 12; text: button.label; color: button.t.bg }
    }
}
