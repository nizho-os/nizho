// The devices for the Bluetooth page, read from BlueZ through KDE's own module. Loaded with the page.
// Pairing is left to KDE's wizard; searching never starts here.
//
// plasma-api: org.kde.bluezqt Manager devices
// plasma-api: org.kde.bluezqt Device name type paired connected battery ubi connectToDevice disconnectFromDevice
// plasma-api-strings: org.kde.bluezqt Phone Keyboard Mouse Headset Headphones AudioVideo
// plasma-api-lib: org.kde.bluezqt libKF6BluezQt.so
// plasma-api: org.kde.bluezqt Battery percentage
//
// SPDX-License-Identifier: GPL-3.0-or-later

import QtQuick
import org.kde.bluezqt as BluezQt

QtObject {
    readonly property var devices: BluezQt.Manager.devices

    function name(device) { return device.name }
    function paired(device) { return device.paired }
    function connected(device) { return device.connected }
    // Percent, or -1 when the device reports none.
    function battery(device) { return device.battery ? device.battery.percentage : -1 }
    function kind(device) {
        var D = BluezQt.Device
        switch (device.type) {
        case D.Phone: return "phone"
        case D.Keyboard: return "keyboard"
        case D.Mouse: return "mouse"
        case D.Headset:
        case D.Headphones: return "headphones"
        case D.AudioVideo: return "speaker"
        default: return "other"
        }
    }
    // Where to send a file, or "" when the address is not in BlueZ's own form. Only this goes into a command.
    function sendTarget(device) {
        var ubi = String(device.ubi)
        return /^\/org\/bluez\/hci[0-9]+\/dev_[0-9A-F_]+$/.test(ubi) ? ubi : ""
    }
    function connectDevice(device) { device.connectToDevice() }
    function disconnectDevice(device) { device.disconnectFromDevice() }
}
