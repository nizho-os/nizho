// Do Not Disturb, the same setting KDE's notifications use.
//
// plasma-api: org.kde.notificationmanager Settings live notificationsInhibitedUntil notificationsInhibitedByApplication revokeApplicationInhibitions save
//
// SPDX-License-Identifier: GPL-3.0-or-later

import QtQuick
import org.kde.notificationmanager as NotificationManager

QtObject {
    id: quiet

    readonly property bool on: settings.notificationsInhibitedByApplication
        || (settings.notificationsInhibitedUntil !== undefined && !isNaN(settings.notificationsInhibitedUntil)
            && settings.notificationsInhibitedUntil > new Date())

    // Only true for a setting with no real end (ours is ten years ahead): never said of a timed one.
    readonly property bool forever: {
        var until = settings.notificationsInhibitedUntil
        return on && until !== undefined && !isNaN(until) && until - new Date() > 366 * 86400000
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
