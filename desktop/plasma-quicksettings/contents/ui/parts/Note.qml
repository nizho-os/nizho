// The quiet last sentence of a page, under a line, with room for a button on the right.
//
// SPDX-License-Identifier: GPL-3.0-or-later

import QtQuick

Item {
    id: note
    required property Theme t
    property string text
    default property alias trailing: tail.data

    implicitWidth: 408
    implicitHeight: Math.max(words.height, tail.height - 10) + 22

    Line { t: note.t; width: parent.width }
    Label { id: words; y: 10 + Math.round((parent.height - 22 - height) / 2); width: parent.width - (tail.width > 0 ? tail.width + 16 : 0); text: note.text; px: 12; lineHeight: 18; wrapMode: Text.Wrap; color: note.t.lo }
    Item { id: tail; anchors.right: parent.right; y: 10 + Math.round((parent.height - 22 - height) / 2); width: childrenRect.width; height: childrenRect.height }
}
