// Do Not Disturb, the same setting Plasma's notification applet and Nizho's quick settings change. On means that
// notifications are held back: until a time the person chose, or because an app asks for it. The same rules as in
// plasma-quicksettings backend/Quiet.qml.
//
// plasma-api: org.kde.notificationmanager Settings live notificationsInhibitedUntil notificationsInhibitedByApplication revokeApplicationInhibitions save
//
// SPDX-License-Identifier: GPL-3.0-or-later

import QtQuick
import org.kde.notificationmanager as NotificationManager

Item {
    id: data

    readonly property alias state: dnd
    // The wall clock, in milliseconds; tests pass their own.
    property var clock: function () { return Date.now() }
    property real now: clock()
    // When a chosen time ends, in milliseconds since 1970; 0 when none is set.
    readonly property var chosen: settings.notificationsInhibitedUntil
    readonly property real until: chosen !== undefined && chosen !== null && !isNaN(chosen) ? Number(chosen) : 0
    onChosenChanged: now = clock()

    function toggle() {
        var target = !dnd.actual
        if (!dnd.request(target))
            return
        if (target) {
            // Until turned off again: a date far enough ahead that it never runs out on its own.
            var d = new Date()
            d.setFullYear(d.getFullYear() + 10)
            settings.notificationsInhibitedUntil = d
        } else {
            settings.notificationsInhibitedUntil = undefined
            settings.revokeApplicationInhibitions()
        }
        settings.save()
    }

    readonly property NotificationManager.Settings settings: NotificationManager.Settings { live: true }
    // Looks again when the time is over, only while one is set. At most a minute apart, as the wait stands still while
    // the computer sleeps; for one without a real end (ours is ten years ahead) every 24 days, all a timer can hold.
    readonly property Timer expiry: Timer {
        repeat: true
        running: data.until > data.now
        interval: data.until - data.now > 366 * 86400000 ? 24 * 86400000 : Math.max(20, Math.min(60000, data.until - data.now + 20))
        onTriggered: data.now = data.clock()
    }
    ToggleState {
        id: dnd
        available: true
        actual: data.settings.notificationsInhibitedByApplication || data.until > data.now
    }
}
