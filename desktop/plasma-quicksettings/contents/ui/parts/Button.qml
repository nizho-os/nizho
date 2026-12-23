// A pill with a word on it: 30 px high as drawn, pressed anywhere in 40. `ink` is the one filled button.
//
// SPDX-License-Identifier: GPL-3.0-or-later

import QtQuick

Press {
    id: button
    required property Theme t
    property string iconName
    property bool ink: false

    label: text
    implicitWidth: Math.max(40, content.width + 24)
    implicitHeight: 40
    opacity: enabled ? 1 : 0.5

    Rectangle {
        anchors.centerIn: parent
        width: parent.width
        height: 30
        radius: 15
        color: button.ink ? button.t.hi : button.hovered ? button.t.sub : button.t.btn
        Rectangle { visible: button.visualFocus; anchors.fill: parent; anchors.margins: -3; radius: 18; color: "transparent"; border.width: 2; border.color: button.t.ok }
    }
    Row {
        id: content
        anchors.centerIn: parent
        spacing: 6
        Icon { visible: button.iconName !== ""; anchors.verticalCenter: parent.verticalCenter; name: button.iconName; size: 16; color: words.color }
        Label { id: words; anchors.verticalCenter: parent.verticalCenter; text: button.text; px: 13; font.weight: Font.Medium; color: button.ink ? button.t.bg : button.t.hi }
    }
}
