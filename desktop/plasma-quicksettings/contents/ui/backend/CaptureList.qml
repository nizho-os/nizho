// Who is using the camera, microphone or screen, as nizho-privacy-dots reports it (read-only). The list is
// empty, not "nobody", when that service isn't running.
//
// plasma-api: org.kde.plasma.workspace.dbus Properties properties updateAll
// plasma-api: org.kde.plasma.workspace.dbus DBusServiceWatcher registered
// plasma-api-strings: org.kde.plasma.workspace.dbus watchedService
// plasma-api-lib: org.kde.plasma.workspace.dbus libKF6ConfigCore.so
//
// SPDX-License-Identifier: GPL-3.0-or-later

import QtQuick
import org.kde.plasma.workspace.dbus as DBus
import "../Captures.js" as C

QtObject {
    readonly property var captures: watcher.registered ? C.parse(String(state.properties.Captures || "[]")) : []

    property QtObject state: DBus.Properties {
        busType: DBus.BusType.Session
        service: "org.nizho.PrivacyIndicator"; path: "/org/nizho/PrivacyIndicator"; iface: "org.nizho.PrivacyIndicator"
    }
    property QtObject watcher: DBus.DBusServiceWatcher {
        busType: DBus.BusType.Session
        watchedService: "org.nizho.PrivacyIndicator"
        onRegisteredChanged: if (registered) state.updateAll()
    }
}
