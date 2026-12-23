// Whether Caps Lock is on.
//
// plasma-api: org.kde.plasma.private.keyboardindicator KeyState key locked
//
// SPDX-License-Identifier: GPL-3.0-or-later

import QtQuick
import org.kde.plasma.private.keyboardindicator

QtObject {
    readonly property bool on: state.locked
    property QtObject state: KeyState { key: Qt.Key_CapsLock }
}
