// A row that opens something: an icon or a coloured dot, one or two lines of text and an arrow.
// 56 px with a second line, 44 px without.
//
// SPDX-License-Identifier: GPL-3.0-or-later

import QtQuick
import "../MenuText.js" as M

Press {
    id: row
    required property Theme t
    property string iconName
    property color dot: "transparent"       // used in place of an icon when set
    property string title
    property string detail
    property string arrow: "caret-right"

    implicitWidth: 408
    implicitHeight: detail === "" ? 44 : 56
    label: detail === "" ? title : title + ". " + detail

    Icon { visible: row.iconName !== ""; x: 6; anchors.verticalCenter: parent.verticalCenter; name: row.iconName; size: 20; color: row.t.hi }
    Rectangle { visible: row.dot.a > 0; x: 12; anchors.verticalCenter: parent.verticalCenter; width: 8; height: 8; radius: 4; color: row.dot }
    Column {
        x: 50
        anchors.verticalCenter: parent.verticalCenter
        width: parent.width - x - 48
        Label { width: parent.width; text: M.plain(row.title); font.weight: Font.Medium; color: row.t.hi }
        Label { width: parent.width; visible: row.detail !== ""; text: M.plain(row.detail); px: 12; color: row.t.lo }
    }
    Icon { x: parent.width - 30; anchors.verticalCenter: parent.verticalCenter; name: row.arrow; size: 16; color: row.t.lo }
    FocusRing { t: row.t; visible: row.visualFocus }
}
