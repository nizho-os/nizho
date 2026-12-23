// Battery: how full, the power mode, what keeps the computer awake, the batteries of other devices, and
// whether the bar shows the number.
//
// `src` is backend/Power.qml and `devices` backend/BluetoothDevices.qml, both loaded with the page.
//
// SPDX-License-Identifier: GPL-3.0-or-later

import QtQuick
import "../MenuText.js" as M
import "../parts"

Page {
    id: page
    property var battery: null              // backend/Battery.qml
    property bool showPercent: false
    property var src: loader.item
    property var devices: others.item

    readonly property bool present: !!battery && battery.present
    readonly property var withBattery: devices ? Array.prototype.filter.call(devices.devices, function (d) {
        return devices.connected(d) && devices.battery(d) >= 0 }) : []

    signal percentWanted(bool on)

    title: i18n("Battery")
    settingsLabel: i18n("Battery settings")
    address: "Battery"

    Loader { id: loader; source: "../backend/Power.qml" }
    Loader { id: others; source: "../backend/BluetoothDevices.qml" }

    function state() {
        if (battery.full) return i18n("Full")
        var d = M.duration(battery.remaining)
        var time = !d ? "" : d[0] > 0 ? i18n("%1 h %2 min", d[0], d[1]) : i18n("%1 min", d[1])
        if (battery.charging) return time ? i18n("Charging, about %1 to full", time) : i18n("Charging")
        if (battery.pluggedIn) return i18n("Not charging")
        return time ? i18n("About %1 left", time) : ""
    }
    function profileName(key) {
        return key === "power-saver" ? i18n("Save power") : key === "performance" ? i18n("Performance") : i18n("Balanced")
    }

    Item {
        visible: page.present
        width: 408
        height: 62
        Accessible.role: Accessible.StaticText
        Accessible.name: page.present ? i18n("Battery %1%", page.battery.percent) + ". " + page.state() : ""
        Label {
            id: big
            height: 36
            px: 32
            lineHeight: 36
            font.weight: Font.Medium
            font.features: ({ "tnum": 1 })
            text: page.present ? page.battery.percent + "%" : ""
            color: M.low(page.battery) ? page.t.warn : page.t.hi
        }
        Label {
            anchors { left: big.right; leftMargin: 12; baseline: big.baseline }
            width: 408 - big.width - 12
            text: page.present ? page.state() : ""
            color: page.t.lo
        }
        Rectangle {
            y: 44
            width: 408
            height: 6
            radius: 3
            color: page.t.track
            Rectangle {
                width: page.present ? Math.round(parent.width * page.battery.percent / 100) : 0
                height: 6
                radius: 3
                color: M.low(page.battery) ? page.t.warn : page.t.ok
            }
        }
    }

    Heading { t: page.t; first: true; visible: modes.visible; text: i18n("Power mode") }
    Segmented {
        id: modes
        objectName: "modes"
        t: page.t
        visible: !!page.src && page.src.profiles.length > 0
        options: page.src ? Array.prototype.map.call(page.src.profiles, function (k) { return { key: k, label: page.profileName(k) } }) : []
        current: page.src ? page.src.profile : ""
        onPicked: key => page.src.setProfile(key)
    }

    Heading { t: page.t; text: i18n("Keeping the computer awake") }
    Repeater {
        model: page.src ? page.src.holders : []
        delegate: ListRow {
            id: holder
            objectName: "holder"
            required property var modelData
            required property int index
            t: page.t
            line: index > 0
            appIcon: modelData.icon
            title: modelData.name
            detail: modelData.reason
            Button { objectName: "letSleep"; t: page.t; text: i18n("Let it sleep"); onClicked: page.src.letSleep(holder.modelData) }
        }
    }
    ListRow {
        t: page.t
        line: !!page.src && page.src.holders.length > 0
        iconName: "coffee"
        title: i18n("Keep awake")
        detail: i18n("No sleep and no screen lock. Uses more power.")
        MenuSwitch {
            objectName: "keepAwake"
            t: page.t
            on: !!page.src && page.src.keptAwake
            label: i18n("Keep awake")
            onClicked: page.src.keepAwake(!page.src.keptAwake, i18n("Keep awake was switched on in the menu"))
        }
    }

    Heading { t: page.t; visible: page.withBattery.length > 0; text: i18n("Other batteries") }
    Repeater {
        model: page.withBattery
        delegate: ListRow {
            objectName: "other"
            required property var modelData
            required property int index
            t: page.t
            line: index > 0
            iconName: page.devices.kind(modelData) === "other" ? "bluetooth" : page.devices.kind(modelData) === "phone" ? "device-mobile"
                    : page.devices.kind(modelData) === "speaker" ? "speaker-high" : page.devices.kind(modelData)
            title: page.devices.name(modelData)
            value: page.devices.battery(modelData) + "%"
        }
    }

    ListRow {
        t: page.t
        title: i18n("Show the percentage in the top bar")
        MenuSwitch {
            objectName: "percentSwitch"
            t: page.t
            on: page.showPercent
            label: i18n("Show the percentage in the top bar")
            onClicked: page.percentWanted(!page.showPercent)
        }
    }
}
