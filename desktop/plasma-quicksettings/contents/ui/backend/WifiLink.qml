// The speed of the link between a Wi-Fi card and the router, as NetworkManager reports it. 0 when it says nothing.
// Loaded only while the details of a network are open.
//
// plasma-api: org.kde.plasma.workspace.dbus Properties properties updateAll
// plasma-api-strings: org.kde.plasma.workspace.dbus service
// plasma-api-lib: org.kde.plasma.workspace.dbus libKF6ConfigCore.so
//
// SPDX-License-Identifier: GPL-3.0-or-later

import QtQuick
import org.kde.plasma.workspace.dbus as DBus

QtObject {
    id: link
    property string card
    readonly property int mbit: Math.round(Number(String(state.properties.Bitrate)) / 1000) || 0

    property QtObject state: DBus.Properties {
        busType: DBus.BusType.System
        service: "org.freedesktop.NetworkManager"; path: link.card; iface: "org.freedesktop.NetworkManager.Device.Wireless"
    }
    onCardChanged: if (card !== "") state.updateAll()
}
