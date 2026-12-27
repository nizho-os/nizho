// The notification of a finished timer. It stays until it is closed.
//
// plasma-api: org.kde.notification Notification componentName eventId iconName flags Persistent autoDelete
//
// SPDX-License-Identifier: GPL-3.0-or-later

import QtQuick
import org.kde.notification

Notification {
    componentName: "plasma_workspace"
    eventId: "notification"
    iconName: "nizho-widget-timer"
    flags: Notification.Persistent
    autoDelete: false
}
