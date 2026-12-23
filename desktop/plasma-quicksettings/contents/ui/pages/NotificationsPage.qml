// Notifications: what Plasma has kept, newest first, and Do Not Disturb. A row can be pressed only when the
// app gave the notification something to do.
//
// SPDX-License-Identifier: GPL-3.0-or-later

import QtQuick
import "../parts"

Page {
    id: page
    property var notes: null
    property var quiet: null
    property var clock: null

    title: i18n("Notifications")
    settingsLabel: i18n("Notification settings")
    address: "Notifications"

    // Opening the list is reading it.
    onNotesChanged: if (notes) notes.seen()

    tail: Button {
        objectName: "clearAll"
        t: page.t
        visible: list.count > 0
        text: i18n("Clear all")
        onClicked: page.notes.clear()
    }

    Label {
        visible: list.count === 0
        width: 408
        height: 44
        text: page.notes ? i18n("No notifications.") : i18n("Unavailable")
        color: page.t.lo
    }
    Repeater {
        id: list
        model: page.notes ? page.notes.model : null
        delegate: ListRow {
            required property var model
            required property int index
            readonly property string theme: page.notes ? page.notes.icon(model) : ""
            readonly property var when: page.notes ? page.notes.when(model) : undefined

            objectName: "note"
            t: page.t
            line: index > 0
            iconName: theme === "" ? "bell" : ""
            appIcon: theme === "" ? undefined : theme
            title: page.notes ? page.notes.title(model) : ""
            detail: [page.notes ? page.notes.app(model) : "", page.clock && when && !isNaN(when) ? page.clock(when) : ""]
                    .filter(function (s) { return s !== "" }).join(", ")
            pressable: !!page.notes && page.notes.actionable(model)
            onClicked: page.notes.open(index)
        }
    }
    ListRow {
        t: page.t
        iconName: "minus-circle"
        title: i18n("Do Not Disturb")
        MenuSwitch {
            objectName: "quietSwitch"
            t: page.t
            enabled: !!page.quiet
            on: !!page.quiet && page.quiet.on
            label: i18n("Do Not Disturb")
            onClicked: page.quiet.toggle()
        }
    }
}
