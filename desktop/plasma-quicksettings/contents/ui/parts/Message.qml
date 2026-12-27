// Something the page has to say or ask: a sentence, one more line, and buttons. `boxed` is a question that belongs
// to the rows around it.
//
// SPDX-License-Identifier: GPL-3.0-or-later

import QtQuick

Item {
    id: message
    required property Theme t
    property string iconName
    property color iconColor: t.hi
    property string title
    property string text
    property bool boxed: false
    property alias extra: more.data         // between the text and the buttons
    default property alias buttons: row.data

    implicitWidth: 408
    implicitHeight: words.y + words.height + (boxed ? 10 : 16)
    Accessible.role: Accessible.StaticText
    Accessible.name: text === "" ? title : title + " " + text

    Rectangle { visible: message.boxed; x: -8; width: parent.width + 16; height: parent.height; radius: 8; color: message.t.tile }
    Icon { visible: message.iconName !== ""; x: 2; y: words.y; name: message.iconName; size: 20; color: message.iconColor }
    Column {
        id: words
        x: message.iconName === "" ? 0 : 36
        y: message.boxed ? 10 : 4
        width: parent.width - x
        Label { width: parent.width; text: message.title; font.weight: Font.Medium; wrapMode: Text.Wrap; color: message.t.hi }
        Item { width: 1; height: visible ? 2 : 0; visible: message.text !== "" && !message.boxed }
        Label { width: parent.width; visible: message.text !== ""; text: message.text; px: message.boxed ? 12 : 13; lineHeight: message.boxed ? 18 : 19; wrapMode: Text.Wrap; color: message.t.lo }
        Column { id: more; width: parent.width }
        // The pills are 30 px high in a press area of 40.
        Item {
            visible: row.children.length > 0
            width: parent.width
            height: message.boxed ? 40 : 42
            Row { id: row; y: message.boxed ? 5 : 7; spacing: 8 }
        }
    }
}
