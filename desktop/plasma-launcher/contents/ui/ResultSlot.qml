/*
    The place of one search result in the list. Every place has the same height, also the first one, whose row is taller:
    that row reaches up over the space the list keeps above its places (its header, `extra` high).

    A place whose own height followed its number left old results on the screen (30 December 2026). When rows go, their
    number becomes -1; the first one then changed its height while Qt (6.11) was still taking the others away, and those
    stayed, drawn under the next results, until the launcher was started again.

    SPDX-License-Identifier: GPL-3.0-or-later
*/

import QtQuick

Item {
    id: slot

    required property int index
    required property var model
    property real rowHeight: 40
    property real leadHeight: 60
    readonly property bool lead: index === 0
    readonly property real extra: leadHeight - rowHeight
    default property alias row: box.data

    height: rowHeight

    Item {
        id: box
        width: slot.width
        y: slot.lead ? -slot.extra : 0
        height: slot.lead ? slot.leadHeight : slot.rowHeight
    }
}
