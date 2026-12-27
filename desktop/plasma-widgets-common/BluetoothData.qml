// Bluetooth from BlueZ, as Plasma's own Bluetooth applet reads it.
//
// plasma-api: org.kde.bluezqt Manager adapters bluetoothOperational bluetoothBlocked
// plasma-api: org.kde.bluezqt Adapter powered
//
// SPDX-License-Identifier: GPL-3.0-or-later

import QtQuick
import org.kde.bluezqt as BluezQt

Item {
    readonly property alias state: bt

    function toggle() {
        var target = !bt.actual
        if (!bt.request(target))
            return
        if (target)
            BluezQt.Manager.bluetoothBlocked = false
        var adapters = BluezQt.Manager.adapters
        for (var i = 0; i < adapters.length; i++)
            adapters[i].powered = target
    }

    ToggleState {
        id: bt
        available: BluezQt.Manager.adapters.length > 0
        actual: BluezQt.Manager.bluetoothOperational
    }
}
