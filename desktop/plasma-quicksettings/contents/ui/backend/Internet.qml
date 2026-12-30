// Whether there is a network, internet, or a sign-in page that waits, as NetworkManager tells it. For the pill in the
// top bar and the menu's first tile: the same file in both (scripts/test-qml-accent-copies.py).
//
// NetworkManager's "limited" alone is not called "no internet": it also says so when only its own check is blocked.
// nizhod must have found as well that its DNS server cannot be reached (DnsStatus "Offline"). These two are not
// independent: on a network that blocks only Quad9, NetworkManager does not find the address of its check either, and
// both say so although the network has internet. The pill says "No internet" then too, and the open pill names all
// three: no internet, a sign-in page, or a blocked DNS server. NetworkManager's "unknown", as when its check is turned
// off, says nothing here.
//
// Told by NetworkManager, never asked on a timer. A new state counts after some seconds, so that nothing flickers
// after sleep or while a network is changed. nizhod sends no signals, so it is read again when this changed.
//
// plasma-api: org.kde.plasma.workspace.dbus Properties properties updateAll
// plasma-api: org.kde.plasma.workspace.dbus DBusServiceWatcher registered
// plasma-api-strings: org.kde.plasma.workspace.dbus service watchedService
// plasma-api-lib: org.kde.plasma.workspace.dbus libKF6ConfigCore.so
//
// SPDX-License-Identifier: GPL-3.0-or-later

import QtQuick
import org.kde.plasma.workspace.dbus as DBus

QtObject {
    id: internet

    // nizhod's DnsStatus as last read, set by whoever uses this.
    property string dns
    // "no-network", "no-internet", "sign-in", or "" when there is nothing to say.
    readonly property string kind: held === 1 ? "no-network" : held === 2 ? "sign-in"
                                 : held === 3 && dns === "Offline" ? "no-internet" : ""
    // nizhod may say something else now.
    signal look()

    // NMConnectivityState: 0 unknown, 1 none, 2 sign-in page, 3 limited, 4 full.
    readonly property int now: watcher.registered ? Number(String(state.properties.Connectivity)) || 0 : 0
    // NMState: changes while a network is being connected.
    readonly property int step: watcher.registered ? Number(String(state.properties.State)) || 0 : 0
    property int held: 0        // the one that counts
    property int calm: 8000     // how long a new one has to last, in ms
    property int sure: 2000     // the same for a sign-in page: NetworkManager has seen the page itself
    property int waits: 0

    function settle() {
        if (now === held) { hold.stop(); return }
        // At once when nizhod has found the same, there or not there: it has waited itself.
        if (now !== 0 && (now === 4) === (dns !== "Offline")) { take(); return }
        var wait = now === 2 ? sure : calm
        if (!hold.running || hold.interval !== wait) { hold.interval = wait; hold.restart() }
    }
    function take() { hold.stop(); waits = 0; held = now }

    onNowChanged: { settle(); again.round = 0; again.restart(); look() }
    onDnsChanged: if (hold.running) settle()
    // No network yet, and one is on its way.
    onStepChanged: if (hold.running && now === 1 && waits < 4) { waits++; hold.restart() }

    property Timer hold: Timer { onTriggered: internet.take() }
    // nizhod looks at once, and has its answer about the internet after 14 seconds at most.
    property Timer again: Timer {
        property int round: 0
        interval: [1500, 3500, 11000][round]
        onTriggered: { internet.look(); if (round < 2) { round++; restart() } }
    }
    property QtObject state: DBus.Properties {
        busType: DBus.BusType.System
        service: "org.freedesktop.NetworkManager"; path: "/org/freedesktop/NetworkManager"; iface: "org.freedesktop.NetworkManager"
    }
    property QtObject watcher: DBus.DBusServiceWatcher {
        busType: DBus.BusType.System
        watchedService: "org.freedesktop.NetworkManager"
        onRegisteredChanged: if (registered) internet.state.updateAll()
    }
}
