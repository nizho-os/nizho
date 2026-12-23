// The notifications Plasma has kept: the same list KDE's notifications applet reads. Pop-ups stay Plasma's.
//
// plasma-api: org.kde.notificationmanager Notifications limit showExpired showDismissed showJobs urgencies sortMode groupMode unreadNotificationsCount lastRead invokeDefaultAction clear ClearExpired SortByDate GroupDisabled LowUrgency NormalUrgency CriticalUrgency
// plasma-api-roles: org.kde.notificationmanager Notifications summary applicationName applicationIconName created updated hasDefaultAction
//
// SPDX-License-Identifier: GPL-3.0-or-later

import QtQuick
import org.kde.notificationmanager as NotificationManager
import "../MenuText.js" as M

QtObject {
    id: notes

    property QtObject model: NotificationManager.Notifications {
        limit: 20
        showExpired: true
        showDismissed: true
        showJobs: false
        urgencies: NotificationManager.Notifications.LowUrgency | NotificationManager.Notifications.NormalUrgency
            | NotificationManager.Notifications.CriticalUrgency
        sortMode: NotificationManager.Notifications.SortByDate
        groupMode: NotificationManager.Notifications.GroupDisabled
    }
    readonly property int unread: model.unreadNotificationsCount

    // What a row's `model` holds.
    function app(model) { return String(model.applicationName || "") }
    function title(model) { return String(model.summary || app(model)).replace(/\s+/g, " ") }
    function icon(model) { return M.themeIcon(model.applicationIconName) }
    function when(model) { return model.updated && !isNaN(model.updated) ? model.updated : model.created }
    function actionable(model) { return !!model.hasDefaultAction }
    function seen() { model.lastRead = new Date() }
    // Only those whose pop-up is gone: one still on the screen is not taken away from under the pointer.
    function clear() { model.clear(NotificationManager.Notifications.ClearExpired) }
    function open(row) { model.invokeDefaultAction(model.index(row, 0)) }
}
