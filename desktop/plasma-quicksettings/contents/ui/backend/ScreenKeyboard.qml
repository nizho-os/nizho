// The on-screen keyboard KWin can show. Offered only when KWin has one and the computer is used as a tablet.
//
// plasma-api: org.kde.plasma.workspace.dbus Properties properties updateAll
// plasma-api-strings: org.kde.plasma.workspace.dbus service
// plasma-api-lib: org.kde.plasma.workspace.dbus libKF6ConfigCore.so
//
// SPDX-License-Identifier: GPL-3.0-or-later

import QtQuick
import org.kde.kirigami as Kirigami
import org.kde.plasma.workspace.dbus as DBus

QtObject {
    readonly property bool available: !!state.properties.available
    readonly property bool needed: available && Kirigami.Settings.tabletMode

    property QtObject state: DBus.Properties {
        busType: DBus.BusType.Session
        service: "org.kde.KWin"; path: "/VirtualKeyboard"; iface: "org.kde.kwin.VirtualKeyboard"
    }
    Component.onCompleted: state.updateAll()
}
