// A row of choices with one picked. `options` is [{ key, label }].
//
// SPDX-License-Identifier: GPL-3.0-or-later

import QtQuick

Rectangle {
    id: seg
    required property Theme t
    property var options: []
    property string current

    signal picked(string key)

    implicitWidth: 408
    implicitHeight: 40
    radius: 8
    color: t.segGround

    Row {
        anchors.fill: parent
        anchors.margins: 3
        Repeater {
            model: seg.options
            delegate: Press {
                id: choice
                required property var modelData
                readonly property bool mine: modelData.key === seg.current
                width: Math.floor((seg.width - 6) / seg.options.length)
                height: parent.height
                label: modelData.label
                Accessible.role: Accessible.RadioButton
                Accessible.checkable: true
                Accessible.checked: mine
                onClicked: seg.picked(modelData.key)
                Rectangle { anchors.fill: parent; radius: 6; color: choice.mine ? seg.t.segPicked : "transparent"; border.width: choice.mine ? 1 : 0; border.color: seg.t.ui }
                Label { anchors.centerIn: parent; text: choice.modelData.label; px: 13; font.weight: Font.Medium; color: choice.mine ? seg.t.hi : seg.t.lo }
                FocusRing { t: seg.t; radius: 6; visible: choice.visualFocus }
            }
        }
    }
}
