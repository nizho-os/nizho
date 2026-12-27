// What nizho-privacy-dots, the detector behind the top bar's dots, last reported (read-only). When it is not running
// or its last look failed, `known` is false: that is "unknown", never "no use".
// `titlesHidden` says whether music titles may be shown: "" when they may, else why not ("shared", "off", "unread"),
// by the same rule as the top bar menu (plasma-quicksettings backend/CaptureList.qml) and Crest. All three are
// tested with the cases in scripts/qml/titles-hidden-cases.js.
//
// plasma-api: org.kde.plasma.workspace.dbus Properties properties
// plasma-api: org.kde.plasma.workspace.dbus DBusServiceWatcher registered
// plasma-api-strings: org.kde.plasma.workspace.dbus watchedService
// plasma-api-lib: org.kde.plasma.workspace.dbus libKF6ConfigCore.so
//
// SPDX-License-Identifier: GPL-3.0-or-later

import QtQuick
import org.kde.plasma.workspace.dbus as DBus

QtObject {
    id: source

    readonly property string text: state ? String(state.properties.Captures || "") : ""
    readonly property string reading: state ? String(state.properties.State || "") : ""
    readonly property bool known: watcher.registered && reading === "ok" && text !== ""
    readonly property string titlesHidden: !watcher.registered ? "off" : reading !== "ok" || settling.running ? "unread"
                                         : shared(text) || sawShare ? "shared" : ""

    // Between the "share your screen" question and the share itself the detector reports nothing for a moment, so a
    // share counts for a while after it was last seen.
    readonly property bool told: known && !settling.running
    readonly property bool sharing: told && shared(text)
    property bool sawShare: false
    onSharingChanged: if (sharing) sawShare = true
    property Timer calm: Timer { interval: 5000; running: source.sawShare && source.told && !source.sharing; onTriggered: source.sawShare = false }

    // A list that can't be read counts as shared.
    function shared(text) {
        var all
        try { all = JSON.parse(text) } catch (e) { return true }
        return !Array.isArray(all) || all.some(function (c) { return !c || typeof c !== "object" || Array.isArray(c) || c.kind === "screen" })
    }

    // Made anew each time the service comes, so nothing from the last one is taken for its reading.
    readonly property var state: reader.object
    property Instantiator reader: Instantiator {
        active: source.watcher.registered
        delegate: DBus.Properties {
            busType: DBus.BusType.Session
            service: "org.nizho.PrivacyIndicator"; path: "/org/nizho/PrivacyIndicator"; iface: "org.nizho.PrivacyIndicator"
        }
    }
    // The service sends `State` first and the list right after it.
    onReadingChanged: settling.restart()
    property Timer settling: Timer { interval: 300 }
    property QtObject watcher: DBus.DBusServiceWatcher {
        busType: DBus.BusType.Session
        watchedService: "org.nizho.PrivacyIndicator"
    }
}
