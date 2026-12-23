// An on/off switch, drawn 38 x 22 as in Settings, pressed anywhere in 40 x 40.
//
// SPDX-License-Identifier: GPL-3.0-or-later

import QtQuick

Press {
    id: toggle
    required property Theme t
    property bool on: false

    implicitWidth: 40
    implicitHeight: 40
    Accessible.role: Accessible.CheckBox
    Accessible.checkable: true
    Accessible.checked: on

    Item {
        anchors.centerIn: parent
        width: 38
        height: 22
        Rectangle { anchors.fill: parent; radius: 11; color: toggle.on ? toggle.t.ok : toggle.t.switchOff; opacity: toggle.enabled ? 1 : 0.5 }
        Rectangle { x: toggle.on ? 18 : 2; y: 2; width: 18; height: 18; radius: 9; color: "#ffffff" }
        Rectangle {
            visible: toggle.visualFocus
            anchors.fill: parent
            anchors.margins: -3
            radius: 14
            color: "transparent"
            border.width: 2
            border.color: toggle.t.ok
        }
    }
}
