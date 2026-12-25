// Who is using the camera, microphone or screen, as nizho-privacy-dots reports it (read-only). The list is
// empty, not "nobody", when that service isn't running.
// `titlesHidden` says whether music titles may be shown: "" when they may, else why not, in Crest's words
// (whyHidden and sharedFrom in desktop/nizho-crest/media.cpp): "shared", "off" (the service isn't there),
// "unread" (it has no reading). Both are tested with the cases in scripts/qml/titles-hidden-cases.js.
//
// plasma-api: org.kde.plasma.workspace.dbus Properties properties
// plasma-api: org.kde.plasma.workspace.dbus DBusServiceWatcher registered
// plasma-api-strings: org.kde.plasma.workspace.dbus watchedService
// plasma-api-lib: org.kde.plasma.workspace.dbus libKF6ConfigCore.so
//
// SPDX-License-Identifier: GPL-3.0-or-later

import QtQuick
import org.kde.plasma.workspace.dbus as DBus
import "../Captures.js" as C

QtObject {
    id: list
    readonly property var captures: C.parse(text || "[]")
    readonly property string titlesHidden: !watcher.registered ? "off" : reading !== "ok" || settling.running ? "unread" : shared(text) || sawShare ? "shared" : ""

    // Between the "share your screen" question, which records the screen for its previews, and the share itself the
    // service reports nothing for a moment. So a share counts for a while after it was last seen, as in Crest.
    readonly property bool told: watcher.registered && reading === "ok" && !settling.running && text !== ""
    readonly property bool sharing: told && shared(text)
    property bool sawShare: false
    onSharingChanged: if (sharing) sawShare = true
    property Timer calm: Timer { interval: 5000; running: list.sawShare && list.told && !list.sharing; onTriggered: list.sawShare = false }

    // A list that can't be read counts as shared.
    function shared(text) {
        var all
        try { all = JSON.parse(text) } catch (e) { return true }
        return !Array.isArray(all) || all.some(function (c) { return !c || typeof c !== "object" || Array.isArray(c) || c.kind === "screen" })
    }

    // Made anew each time the service comes, so nothing from the last one is taken for its reading.
    readonly property var state: reader.object
    property Instantiator reader: Instantiator {
        active: list.watcher.registered
        delegate: DBus.Properties {
            busType: DBus.BusType.Session
            service: "org.nizho.PrivacyIndicator"; path: "/org/nizho/PrivacyIndicator"; iface: "org.nizho.PrivacyIndicator"
        }
    }
    // One property for each of the two: a longer expression that reads the bus itself misses the first answer.
    readonly property string reading: state ? String(state.properties.State || "") : ""
    readonly property string text: state ? String(state.properties.Captures || "") : ""
    // The service sends `State` first and the list right after it.
    onReadingChanged: settling.restart()
    property Timer settling: Timer { interval: 300 }
    property QtObject watcher: DBus.DBusServiceWatcher {
        busType: DBus.BusType.Session
        watchedService: "org.nizho.PrivacyIndicator"
    }
}
