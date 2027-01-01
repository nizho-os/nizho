// The name in the bar as one button with the mark before it: it covers the whole widget and the space that the panel
// leaves between the two, so there is no place in between that does nothing.
//
// SPDX-License-Identifier: GPL-3.0-or-later

import QtQuick
import org.kde.kirigami as Kirigami

MouseArea {
    // The panel's space, and a little more: what lies over the mark does the same as the mark.
    anchors.leftMargin: -Kirigami.Units.smallSpacing
    cursorShape: Qt.PointingHandCursor
}
