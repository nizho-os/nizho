// One row of a long list, a button all of it: an icon, a name, a quiet word on the right and, when it opens
// something, an arrow. 40 px, 56 with a second line.
//
// SPDX-License-Identifier: GPL-3.0-or-later

import QtQuick
import "../MenuText.js" as M

Press {
    id: row
    required property Theme t
    property string iconName
    property string title
    property string detail
    property string value
    property bool arrow: false
    property string spoken                  // said by a screen reader, not drawn

    implicitWidth: 408
    implicitHeight: detail === "" ? 40 : 56
    label: [title, detail, value, spoken].filter(function (part) { return part !== "" }).join(". ")

    Rectangle { anchors { fill: parent; leftMargin: -8; rightMargin: -8 } radius: 8; color: row.hovered ? row.t.tile : "transparent" }
    Icon { x: 2; anchors.verticalCenter: parent.verticalCenter; name: row.iconName; size: 20; color: row.t.hi }
    Column {
        x: 36
        anchors.verticalCenter: parent.verticalCenter
        width: parent.width - x - (row.arrow ? 28 : 0) - (amount.visible ? amount.width + 12 : 0)
        Label { width: parent.width; text: M.plain(row.title); clip: true; font.weight: Font.Medium; color: row.t.hi }
        Label { width: parent.width; visible: row.detail !== ""; text: M.plain(row.detail); px: 12; color: row.t.lo }
    }
    Label {
        id: amount
        visible: row.value !== ""
        anchors { right: parent.right; rightMargin: row.arrow ? 28 : 0; verticalCenter: parent.verticalCenter }
        text: row.value
        px: 12
        font.features: ({ "tnum": 1 })
        color: row.t.lo
    }
    Icon { visible: row.arrow; anchors { right: parent.right; verticalCenter: parent.verticalCenter } name: "caret-right"; size: 16; color: row.t.lo }
    FocusRing { t: row.t; visible: row.visualFocus }
}
