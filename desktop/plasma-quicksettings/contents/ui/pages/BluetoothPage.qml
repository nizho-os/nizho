// Bluetooth: what is connected, what is paired and not connected, and the way to pair something new.
//
// `src` is backend/BluetoothDevices.qml, loaded with the page. Device names are only ever shown.
//
// SPDX-License-Identifier: GPL-3.0-or-later

import QtQuick
import "../parts"

Page {
    id: page
    property var bt: null                   // backend/Bluetooth.qml
    property var src: loader.item

    readonly property bool hasAdapter: !!bt && bt.hasAdapter
    readonly property bool on: hasAdapter && bt.on
    readonly property var mine: on && src ? Array.prototype.filter.call(src.devices, function (d) { return src.paired(d) }) : []
    readonly property var connected: mine.filter(function (d) { return src.connected(d) })
    readonly property var waiting: mine.filter(function (d) { return !src.connected(d) })

    title: i18n("Bluetooth")
    settingsLabel: i18n("Bluetooth settings")
    address: "Bluetooth"

    Loader { id: loader; source: "../backend/BluetoothDevices.qml" }

    tail: MenuSwitch {
        objectName: "bluetoothSwitch"
        t: page.t
        visible: page.hasAdapter
        on: page.on
        label: i18n("Bluetooth")
        onClicked: page.bt.setOn(!page.bt.on)
    }

    function kindName(kind) {
        return kind === "phone" ? i18n("Phone") : kind === "keyboard" ? i18n("Keyboard") : kind === "mouse" ? i18n("Mouse")
             : kind === "headphones" ? i18n("Headphones") : kind === "speaker" ? i18n("Sound device") : ""
    }
    function icon(kind) {
        return kind === "phone" ? "device-mobile" : kind === "keyboard" ? "keyboard" : kind === "mouse" ? "mouse"
             : kind === "headphones" ? "headphones" : kind === "speaker" ? "speaker-high" : "bluetooth"
    }

    Label {
        visible: !page.on
        width: 408
        height: implicitHeight + 16
        verticalAlignment: Text.AlignTop
        wrapMode: Text.Wrap
        color: page.t.lo
        text: !page.hasAdapter ? i18n("No Bluetooth adapter found.") : i18n("Bluetooth is off. Turn it on to use headphones, a mouse or a keyboard without a wire.")
    }

    component DeviceRow: ListRow {
        id: entry
        required property var device
        required property int index
        readonly property string kind: page.src.kind(device)
        readonly property bool linked: page.src.connected(device)
        property bool waitingFor: false     // a connection was asked for
        t: page.t
        line: index > 0
        iconName: page.icon(kind)
        title: page.src.name(device)
        detail: {
            var parts = [page.kindName(kind)]
            var level = page.src.battery(device)
            if (linked && level >= 0) parts.push(i18n("Battery %1%", level))
            if (waitingFor && !linked) parts.push(i18n("Connecting"))
            return parts.filter(function (p) { return p !== "" }).join(". ")
        }
        onLinkedChanged: waitingFor = false
        Timer { running: entry.waitingFor; interval: 20000; onTriggered: entry.waitingFor = false }
        Button {
            objectName: "send"
            t: page.t
            visible: entry.kind === "phone" && !entry.linked && page.src.sendTarget(entry.device) !== ""
            text: i18n("Send a file")
            onClicked: page.requested("send:" + page.src.sendTarget(entry.device))
        }
        Button {
            objectName: "connect"
            t: page.t
            text: entry.linked ? i18n("Disconnect") : i18n("Connect")
            enabled: !entry.waitingFor
            onClicked: {
                if (entry.linked) page.src.disconnectDevice(entry.device)
                else { entry.waitingFor = true; page.src.connectDevice(entry.device) }
            }
        }
    }

    Heading { t: page.t; first: true; visible: page.connected.length > 0; text: i18n("Connected") }
    Repeater {
        model: page.connected
        delegate: DeviceRow { required property var modelData; device: modelData }
    }
    Heading { t: page.t; first: page.connected.length === 0; visible: page.waiting.length > 0; text: i18n("Paired, not connected") }
    Repeater {
        model: page.waiting
        delegate: DeviceRow { required property var modelData; device: modelData }
    }
    ListRow {
        objectName: "pair"
        t: page.t
        visible: page.on
        line: page.mine.length > 0
        pressable: true
        iconName: "plus"
        title: i18n("Pair a new device")
        onClicked: page.requested("pair")
        Icon { name: "caret-right"; size: 16; color: page.t.lo }
    }
}
