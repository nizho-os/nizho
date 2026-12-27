// The blocked devices. A phone can change its address and come back, and this says so.
//
// SPDX-License-Identifier: GPL-3.0-or-later

import QtQuick

Column {
    id: list
    required property Theme t
    required property var hotspot
    required property var page              // `asking`: "blocked" while the new password is being asked about
    property bool first: false              // directly under the page's name
    readonly property int count: hotspot.blocked.count

    width: 408

    function when(seconds) {
        if (seconds <= 0) return hotspot.w("blocked_unknown")
        var d = new Date(seconds * 1000)
        var day = Qt.formatDate(d, d.getFullYear() === new Date().getFullYear() ? "d MMM" : "d MMM yyyy")
        return hotspot.w("blocked_at", { time: day + ", " + d.toLocaleTimeString(Qt.locale(), Locale.ShortFormat) })
    }

    Item { visible: undone.visible; width: 1; height: 4 }
    Message {
        id: undone
        objectName: "undone"
        t: list.t
        visible: list.hotspot.undone !== ""
        boxed: true
        iconName: "arrow-counter-clockwise"
        title: list.hotspot.w("unblocked", { name: list.hotspot.undone })
        text: list.hotspot.w("unblocked_text")
    }
    Item { visible: undone.visible && list.count === 0; width: 1; height: 12 }
    Message {
        objectName: "notice"
        t: list.t
        visible: list.hotspot.notice === "NotBlocked"
        boxed: true
        iconName: "warning-circle"
        iconColor: list.t.bad
        title: visible ? list.hotspot.sentence(list.hotspot.notice) : ""
    }
    Heading { visible: list.count > 0; first: list.first; t: list.t; text: list.hotspot.w("blocked") }
    Repeater {
        model: list.hotspot.blocked
        delegate: Column {
            id: device
            required property int index
            required property string address
            required property string name
            required property real when
            readonly property string title: list.hotspot.nameOf(device)
            readonly property bool busy: list.hotspot.work[address] !== undefined
            readonly property string trouble: busy ? "" : list.hotspot.trouble[address] || ""
            width: 408
            Component.onDestruction: if (list && list.page) list.page.rowLeft()

            ListRow {
                objectName: "blockedDevice"
                t: list.t
                line: device.index > 0
                iconName: "prohibit"
                title: device.title
                detail: device.busy ? list.hotspot.w(list.hotspot.work[address] === "unblock" ? "unblocking" : "blocking") : list.hotspot.w("address_ending", { end: device.address.slice(-5) }) + ". " + list.when(device.when) + "."
                Spinner { visible: device.busy; anchors.verticalCenter: parent.verticalCenter; color: list.t.lo }
                Button {
                    objectName: "unblock"
                    visible: !device.busy
                    t: list.t
                    text: list.hotspot.w("unblock")
                    label: list.hotspot.w("unblock_name", { name: device.title })
                    onClicked: list.hotspot.unblock(device.address)
                }
            }
            Trouble { x: 36; t: list.t; hotspot: list.hotspot; word: device.trouble; width: 304; bottomPadding: 10 }
        }
    }
    Note {
        visible: list.count > 0 && !asker.active
        t: list.t
        text: list.hotspot.w("keep_out")
        Button { id: changeButton; objectName: "newPassword"; t: list.t; text: list.hotspot.w("change_password"); onClicked: list.page.ask("blocked", changeButton) }
    }
    Loader { id: asker; active: list.count > 0 && list.page.asking === "blocked"; visible: active; width: 408; sourceComponent: NewPassword { t: list.t; hotspot: list.hotspot; page: list.page } }
    Item { visible: asker.active; width: 1; height: 15 }
}
