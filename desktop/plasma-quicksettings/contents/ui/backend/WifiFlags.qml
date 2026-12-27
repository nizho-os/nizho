// What an access point says about itself, for a network whose security KDE calls "unknown": that is what KDE writes
// for a new network without a password, but also for one it cannot make out. Read once when its row shows; after
// that NetworkManager tells of changes itself. No timer and no process.
//
// plasma-api: org.kde.plasma.workspace.dbus Properties properties updateAll
// plasma-api-strings: org.kde.plasma.workspace.dbus service
// plasma-api-lib: org.kde.plasma.workspace.dbus libKF6ConfigCore.so
//
// SPDX-License-Identifier: GPL-3.0-or-later

import QtQuick
import QtQml.Models
import org.kde.plasma.workspace.dbus as DBus

QtObject {
    id: flags
    property string point
    // Only when all three have been read: no "privacy" bit (0x1; the others are about WPS), no WPA, no WPA2 or WPA3.
    readonly property bool open: number(privacy) % 2 === 0 && number(wpa) === 0 && number(rsn) === 0
    // Each by its own name: looked up as properties[name], Plasma's map does not give the second one.
    readonly property var privacy: state ? state.properties.Flags : undefined
    readonly property var wpa: state ? state.properties.WpaFlags : undefined
    readonly property var rsn: state ? state.properties.RsnFlags : undefined
    function number(value) { return value === undefined || value === null ? NaN : Number(String(value)) }

    // A new reader for every access point: one that is given another path keeps the old answer, or none comes.
    property QtObject state: null
    property Instantiator reader: Instantiator {
        model: flags.point === "" ? [] : [flags.point]
        delegate: DBus.Properties {
            required property string modelData
            busType: DBus.BusType.System
            service: "org.freedesktop.NetworkManager"; path: modelData; iface: "org.freedesktop.NetworkManager.AccessPoint"
            Component.onCompleted: updateAll()
        }
        onObjectAdded: (index, object) => flags.state = object
        onObjectRemoved: (index, object) => { if (flags.state === object) flags.state = null }
    }
}
