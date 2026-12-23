// A row for something in use now: an icon, one or two lines of text and, on the right, its controls.
// 56 px with a second line, 44 px without.
//
// SPDX-License-Identifier: GPL-3.0-or-later

import QtQuick

Item {
    id: row
    required property Theme t
    property string iconName
    property string title
    property string detail
    property int gap: 0                     // between the controls: pills need it, round icons do not
    default property alias trailing: tail.data

    implicitWidth: 408
    implicitHeight: detail === "" ? 44 : 56
    height: implicitHeight

    Icon { x: 6; anchors.verticalCenter: parent.verticalCenter; name: row.iconName; size: 20; color: row.t.hi }
    Column {
        x: 50
        anchors.verticalCenter: parent.verticalCenter
        width: row.width - x - (tail.width > 0 ? tail.width + 12 : 0)
        Label { width: parent.width; text: row.title; font.weight: Font.Medium; color: row.t.hi }
        Label { width: parent.width; visible: row.detail !== ""; text: row.detail; px: 12; color: row.t.lo }
    }
    Row {
        id: tail
        anchors { right: parent.right; verticalCenter: parent.verticalCenter }
        spacing: row.gap
    }
}
