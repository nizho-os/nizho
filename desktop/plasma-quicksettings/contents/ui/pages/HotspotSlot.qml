// Where the hotspot row will go. Nothing is shown and nothing is made: KDE's own call would name the
// network after the login name.
//
// SPDX-License-Identifier: GPL-3.0-or-later

import QtQuick

Item {
    readonly property bool available: false
    visible: available
    implicitHeight: 0
}
