// Do Not Disturb, the same setting KDE's notifications use. On means that notifications are held back: until a time
// the person chose, or because an app asks for it. The same rules as in plasma-widgets-common DndData.qml.
//
// plasma-api: org.kde.notificationmanager Settings live notificationsInhibitedUntil notificationsInhibitedByApplication revokeApplicationInhibitions save
//
// SPDX-License-Identifier: GPL-3.0-or-later

import QtQuick
import org.kde.notificationmanager as NotificationManager

QtObject {
    id: quiet

    // The wall clock, in milliseconds; tests pass their own.
    property var clock: function () { return Date.now() }
    property real now: clock()
    // When a chosen time ends, in milliseconds since 1970; 0 when none is set.
    readonly property var chosen: settings.notificationsInhibitedUntil
    readonly property real until: chosen !== undefined && chosen !== null && !isNaN(chosen) ? Number(chosen) : 0
    onChosenChanged: now = clock()

    readonly property bool on: settings.notificationsInhibitedByApplication || until > now
    // Only true for a setting with no real end (ours is ten years ahead): never said of a timed one.
    readonly property bool forever: until - now > 366 * 86400000

    // Looks again when the time is over, only while one is set. At most a minute apart, as the wait stands still while
    // the computer sleeps; for one without a real end every 24 days, all a timer can hold.
    readonly property Timer expiry: Timer {
        repeat: true
        running: quiet.until > quiet.now
        interval: quiet.forever ? 24 * 86400000 : Math.max(20, Math.min(60000, quiet.until - quiet.now + 20))
        onTriggered: quiet.now = quiet.clock()
    }

    function toggle() {
        if (on) {
            settings.notificationsInhibitedUntil = undefined
            settings.revokeApplicationInhibitions()
        } else {
            // Until turned off again: a date far enough ahead that it never runs out on its own.
            var d = new Date()
            d.setFullYear(d.getFullYear() + 10)
            settings.notificationsInhibitedUntil = d
        }
        settings.save()
    }

    property QtObject settings: NotificationManager.Settings { live: true }
}
