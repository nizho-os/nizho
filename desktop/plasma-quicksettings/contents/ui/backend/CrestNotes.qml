// Tells Crest how many notifications nobody has looked at yet: the number alone, never a text or a program's name.
// It is sent when it changes and when Crest starts; without Crest nothing is sent. A click on the number in Crest
// comes back as `wanted`, with the name of the screen it was clicked on.
//
// plasma-api: org.kde.plasma.workspace.dbus DBusServiceWatcher busType registered
// plasma-api: org.kde.plasma.workspace.dbus SignalWatcher busType service path iface
// plasma-api: org.kde.plasma.workspace.dbus SessionBus asyncCall
// plasma-api-strings: org.kde.plasma.workspace.dbus watchedService
//
// SPDX-License-Identifier: GPL-3.0-or-later

import QtQuick
import org.kde.plasma.workspace.dbus as DBus

QtObject {
    id: crest
    property int count: -1              // -1: not known, then nothing is said
    readonly property bool there: watcher.registered
    signal wanted(string output)

    onCountChanged: tell()
    onThereChanged: tell()
    function tell() {
        if (!there || count < 0) return
        DBus.SessionBus.asyncCall({ service: "org.nizho.Crest", path: "/Crest", iface: "org.nizho.Crest",
                                    member: "Notifications", arguments: [count], signature: "(i)" })
    }
    property QtObject watcher: DBus.DBusServiceWatcher { busType: DBus.BusType.Session; watchedService: "org.nizho.Crest" }
    property QtObject clicks: DBus.SignalWatcher {
        busType: DBus.BusType.Session
        service: "org.nizho.Crest"; path: "/Crest"; iface: "org.nizho.Crest"
        signal dbusShowNotifications(output: string)
        onDbusShowNotifications: output => crest.wanted(String(output))
    }
}
