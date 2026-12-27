// The name of a group of rows on a page. The first one on a page sits closer to the header.
//
// SPDX-License-Identifier: GPL-3.0-or-later

import QtQuick
import "../MenuText.js" as M

Item {
    id: heading
    required property Theme t
    property string text
    property bool first: false

    implicitWidth: 408
    implicitHeight: first ? 24 : 36
    Accessible.role: Accessible.Heading
    Accessible.name: M.plain(text)

    Label { y: heading.first ? 2 : 14; width: parent.width; text: M.plain(heading.text); px: 12; font.weight: Font.DemiBold; color: heading.t.lo }
}
