// The devices on the hotspot, and blocking one. A device that is blocked but could not be disconnected stays in
// this list and says so.
//
// SPDX-License-Identifier: GPL-3.0-or-later

import QtQuick

Column {
    id: list
    required property Theme t
    required property var hotspot
    required property var page              // `asking`: "block <address>" or "own <address>"
    property bool first: false              // directly under the page's name
    readonly property int count: hotspot.devices.count

    width: 408

    function lasted(seconds) {
        var min = Math.floor(seconds / 60), h = Math.floor(min / 60)
        if (min < 1) return hotspot.w("connected_now")
        var time = h > 0 ? hotspot.w("hours", { h: h, n: min % 60 }) : hotspot.w("minutes", { n: min })
        // A time is not broken over two lines.
        return hotspot.w("connected_for", { time: time }).replace(/ /g, "\u00a0")
    }

    Heading {
        t: list.t
        first: list.first
        // "No device" only once the list has been read.
        text: list.count > 0 ? list.hotspot.w("connected", { n: list.count }) : list.hotspot.listError !== "" || !list.hotspot.listed ? list.hotspot.w("devices") : list.hotspot.w("no_device")
    }
    Label {
        visible: list.count === 0 && (list.hotspot.listed || list.hotspot.listError !== "")
        width: 408
        bottomPadding: 12
        text: list.hotspot.listError !== "" ? list.hotspot.sentence(list.hotspot.listError) : list.hotspot.w("no_device_text")
        px: 13
        lineHeight: 19
        wrapMode: Text.Wrap
        color: list.hotspot.listError !== "" ? list.t.bad : list.t.lo
    }
    Message {
        objectName: "notice"
        t: list.t
        visible: list.hotspot.notice === "NotJoined"
        boxed: true
        iconName: "warning-circle"
        iconColor: list.t.bad
        title: visible ? list.hotspot.sentence(list.hotspot.notice) : ""
    }
    Repeater {
        id: rows
        model: list.hotspot.devices
        delegate: Column {
            id: device
            required property int index
            required property string address
            required property string ip
            required property string name
            required property int seconds
            required property bool stopped  // blocked, and the service saw its traffic being stopped
            readonly property string title: list.hotspot.nameOf(device)
            readonly property string ending: list.hotspot.w("address_ending", { end: address.slice(-5) })
            readonly property string where: ip !== "" ? ip : list.hotspot.w("no_ip")
            readonly property bool twin: list.hotspot.isShared(title)
            readonly property bool busy: list.hotspot.work[address] !== undefined
            readonly property bool still: list.hotspot.blockedSet[address] === true && list.hotspot.work[address] !== "block"
            readonly property bool asking: !busy && !still && list.page.asking === "block " + address
            readonly property string trouble: busy ? "" : list.hotspot.trouble[address] || ""
            readonly property bool boxed: asking || still
            width: 408
            Component.onDestruction: if (list && list.page) list.page.rowLeft()

            ListRow {
                objectName: "device"
                visible: !device.boxed
                t: list.t
                line: device.index > 0 && !(rows.itemAt(device.index - 1) || device).boxed
                iconName: "devices"
                title: device.title
                detail: device.busy ? list.hotspot.w(list.hotspot.work[device.address] === "unblock" ? "unblocking" : "blocking")
                      : device.where + ". " + (device.name === "" || device.twin ? device.ending + ". " : "") + list.lasted(device.seconds) + "."
                Spinner { visible: device.busy; anchors.verticalCenter: parent.verticalCenter; color: list.t.lo }
                Button {
                    id: blockButton
                    objectName: "block"
                    visible: !device.busy
                    t: list.t
                    text: list.hotspot.w("block")
                    label: list.hotspot.w("block_name", { name: device.title }) + (device.twin ? ", " + device.ending : "")
                    onClicked: list.page.ask("block " + device.address, blockButton)
                }
            }
            Column {
                visible: device.trouble !== "" && !device.still
                x: 36
                width: 304
                bottomPadding: 10
                Trouble { objectName: "trouble"; t: list.t; hotspot: list.hotspot; word: device.trouble; width: 304 }
                Item {
                    visible: device.trouble === "OwnNetwork" && list.page.asking !== "own " + device.address
                    width: 300
                    height: 38
                    Button { id: ownButton; objectName: "ownNetwork"; x: 22; y: 3; t: list.t; text: list.hotspot.w("change_password"); onClicked: list.page.ask("own " + device.address, ownButton) }
                }
            }
            Loader { active: list.page.asking === "own " + device.address && device.trouble !== ""; visible: active; width: 408; sourceComponent: NewPassword { t: list.t; hotspot: list.hotspot; page: list.page } }
            Loader {
                active: device.asking
                visible: active
                width: 408
                sourceComponent: Message {
                    objectName: "blockQuestion"
                    t: list.t
                    boxed: true
                    iconName: "devices"
                    title: list.hotspot.w("block_ask", { name: device.title })
                    text: device.where + ". " + device.ending + ".\n" + list.hotspot.w("block_text")
                    // Keep first in line for the keyboard: a key held down on Block must not answer the question too.
                    Component.onCompleted: keep.forceActiveFocus(Qt.OtherFocusReason)
                    Button { objectName: "blockNow"; t: list.t; ink: true; text: list.hotspot.w("block"); onClicked: { var a = device.address; list.page.closeQuestion(); list.hotspot.block(a) } }
                    Button { id: keep; objectName: "keep"; t: list.t; text: list.hotspot.w("keep"); onClicked: list.page.closeQuestion() }
                }
            }
            // Blocked, but still connected: its traffic is stopped, or nobody knows. Never "disconnected" here.
            Item {
                objectName: "still"
                visible: device.still
                width: 408
                height: box.height + 20
                Rectangle { x: -8; width: parent.width + 16; height: parent.height; radius: 8; color: list.t.tile }
                Icon { x: 2; y: 10; name: "devices"; size: 20; color: list.t.hi }
                Column {
                    id: box
                    x: 36
                    y: 10
                    width: 372 - undo.width - 12
                    Label { width: parent.width; text: device.title; font.weight: Font.Medium; color: list.t.hi }
                    Label { width: parent.width; text: device.where + ". " + device.ending + "."; px: 12; wrapMode: Text.Wrap; color: list.t.lo }
                    Item { width: 1; height: 8 }
                    Row {
                        spacing: 6
                        Icon { name: "warning"; size: 18; color: list.t.warn }
                        Label { width: box.width - 24; text: list.hotspot.w(device.stopped ? "still" : "still_unknown"); px: 13; lineHeight: 18; font.weight: Font.Medium; wrapMode: Text.Wrap; color: list.t.hi }
                    }
                    Item { width: 1; height: 2 }
                    Label { x: 24; width: parent.width - 24; text: list.hotspot.w(device.stopped ? "still_text" : "still_unknown_text"); px: 12; lineHeight: 18; wrapMode: Text.Wrap; color: list.t.lo }
                    Trouble { t: list.t; hotspot: list.hotspot; word: device.trouble; width: parent.width; topPadding: 6; visible: device.still && word !== "" }
                }
                Button {
                    id: undo
                    // While it is not known, blocking again is what finds out; unblocking is on the devices page.
                    readonly property bool again: !device.stopped
                    objectName: again ? "blockStill" : "unblockStill"
                    anchors.right: parent.right
                    y: 5
                    t: list.t
                    enabled: !device.busy
                    text: list.hotspot.w(device.busy ? (list.hotspot.work[device.address] === "unblock" ? "unblocking" : "blocking") : again ? "block" : "unblock")
                    label: list.hotspot.w(again ? "block_name" : "unblock_name", { name: device.title })
                    onClicked: if (again) list.hotspot.block(device.address); else list.hotspot.unblock(device.address)
                }
            }
        }
    }
}
