// Bluetooth, read from BlueZ through KDE's own module. The only file that imports it.
//
// plasma-api: org.kde.bluezqt Manager adapters connectedDevices bluetoothOperational bluetoothBlocked
// plasma-api: org.kde.bluezqt Adapter powered
// plasma-api: org.kde.bluezqt Device name
//
// SPDX-License-Identifier: GPL-3.0-or-later

import QtQuick
import org.kde.bluezqt as BluezQt

QtObject {
    readonly property bool hasAdapter: BluezQt.Manager.adapters.length > 0
    readonly property bool on: BluezQt.Manager.bluetoothOperational
    readonly property int connected: BluezQt.Manager.connectedDevices.length
    readonly property string deviceName: connected > 0 ? BluezQt.Manager.connectedDevices[0].name : ""

    // As KDE's own switch does it: unblock the radio, then power every adapter.
    function setOn(value) {
        BluezQt.Manager.bluetoothBlocked = !value
        var adapters = BluezQt.Manager.adapters
        for (var i = 0; i < adapters.length; i++) adapters[i].powered = value
    }
}
