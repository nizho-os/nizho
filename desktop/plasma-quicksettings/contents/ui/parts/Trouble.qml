// Why something did not work, in the sentence of its error.
//
// SPDX-License-Identifier: GPL-3.0-or-later

import QtQuick

Row {
    id: trouble
    required property Theme t
    required property var hotspot
    property string word

    visible: word !== ""
    spacing: 6
    Icon { name: "warning-circle"; size: 16; color: trouble.t.bad }
    Label { width: trouble.width - 22; text: trouble.word === "" ? "" : trouble.hotspot.sentence(trouble.word); px: 12; lineHeight: 17; font.weight: Font.Medium; wrapMode: Text.Wrap; color: trouble.t.bad }
}
