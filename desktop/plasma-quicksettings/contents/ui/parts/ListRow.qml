// One row of a page: an icon, one or two lines of text and, on the right, what can be done (buttons, a
// switch, a value). 56 px with a second line, 44 px without; taller when the second line wraps. With
// `pressable` the whole row is a button too.
//
// SPDX-License-Identifier: GPL-3.0-or-later

import QtQuick
import org.kde.kirigami as Kirigami
import "../MenuText.js" as M

Item {
    id: row
    required property Theme t
    property string iconName
    property var appIcon                   // an app's own icon (theme name), in place of iconName
    property string title
    property string detail
    property string value                  // quiet text on the right
    property bool line: true               // the line above
    property bool pressable: false
    property bool radio: false             // one choice of a group: the row is a radio button
    property bool checked: false
    default property alias trailing: tail.data
    readonly property Item button: press

    signal clicked()

    readonly property int textLeft: iconName !== "" || appIcon !== undefined ? 36 : 0

    implicitWidth: 408
    implicitHeight: Math.max(detail === "" ? 44 : 56, words.height + 18)
    height: implicitHeight

    Line { t: row.t; visible: row.line; width: parent.width }

    Press {
        id: press
        anchors.fill: parent
        enabled: row.pressable
        visible: row.pressable
        label: [row.title, row.detail, row.value].filter(function (part) { return part !== "" }).join(". ")
        Accessible.role: row.radio ? Accessible.RadioButton : Accessible.Button
        Accessible.checkable: row.radio
        Accessible.checked: row.radio && row.checked
        onClicked: row.clicked()
        Rectangle { anchors.fill: parent; anchors.leftMargin: -8; anchors.rightMargin: -8; radius: 8; color: press.hovered ? row.t.tile : "transparent" }
        FocusRing { t: row.t; visible: press.visualFocus }
    }
    Icon { visible: row.iconName !== ""; x: 2; anchors.verticalCenter: parent.verticalCenter; name: row.iconName; size: 20; color: row.t.hi }
    Kirigami.Icon { visible: row.appIcon !== undefined; anchors.verticalCenter: parent.verticalCenter; width: 24; height: 24; source: row.appIcon === undefined ? "" : row.appIcon || "audio-x-generic"; fallback: "audio-x-generic" }
    Column {
        id: words
        x: row.textLeft
        anchors.verticalCenter: parent.verticalCenter
        width: row.width - x - (tail.width > 0 ? tail.width + 12 : 0) - (amount.visible ? amount.width + 12 : 0)
        Label { width: parent.width; text: M.plain(row.title); clip: true; font.weight: Font.Medium; color: row.t.hi }
        Label { width: parent.width; visible: row.detail !== ""; text: M.plain(row.detail); px: 12; color: row.t.lo; wrapMode: Text.Wrap }
    }
    Label { id: amount; visible: row.value !== ""; anchors { right: tail.left; rightMargin: tail.width > 0 ? 8 : 0; verticalCenter: parent.verticalCenter } text: M.plain(row.value); px: 12; font.features: ({ "tnum": 1 }); color: row.t.lo }
    Row {
        id: tail
        anchors { right: parent.right; verticalCenter: parent.verticalCenter }
        spacing: 6
        Rectangle {
            visible: row.radio
            anchors.verticalCenter: parent.verticalCenter
            width: 20
            height: 20
            radius: 10
            color: "transparent"
            border.width: row.checked ? 6 : 2
            border.color: row.checked ? row.t.ok : row.t.knobEdge
        }
    }
}
