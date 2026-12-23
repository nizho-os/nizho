// The keyboard focus mark: 2 px in the accent, just inside its parent.
//
// SPDX-License-Identifier: GPL-3.0-or-later

import QtQuick

Rectangle {
    required property Theme t
    anchors.fill: parent
    radius: 8
    color: "transparent"
    border.width: 2
    border.color: t.ok
}
