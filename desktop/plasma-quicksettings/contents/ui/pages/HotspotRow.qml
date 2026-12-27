// The way to the hotspot in the Wi-Fi page. `hotspot` is backend/Hotspot.qml, or null while the hotspot is not
// offered (main.qml): then there is no row.
//
// SPDX-License-Identifier: GPL-3.0-or-later

import QtQuick
import "../parts"

Column {
    id: way
    required property Theme t
    property var hotspot: null
    readonly property bool on: !!hotspot && hotspot.state === "on"
    readonly property bool moving: !!hotspot && (hotspot.state === "starting" || hotspot.state === "stopping")
    readonly property Item button: row.button

    signal opened()

    width: 408
    visible: !!hotspot

    // How many devices have joined, only while this row shows.
    Timer { running: way.visible && way.on; interval: 3000; repeat: true; triggeredOnStart: true; onTriggered: way.hotspot.readDevices() }

    ListRow {
        id: row
        objectName: "hotspotRow"
        t: way.t
        line: false
        pressable: true
        iconName: "broadcast"
        title: !way.hotspot ? "" : way.on ? way.hotspot.w("hotspot_on") : way.hotspot.w("hotspot")
        detail: !way.on ? "" : !way.hotspot.listed ? way.hotspot.name
              : way.hotspot.devices.count === 0 ? way.hotspot.w("name_no_device", { name: way.hotspot.name })
              : way.hotspot.devices.count === 1 ? way.hotspot.w("name_one_device", { name: way.hotspot.name })
              : way.hotspot.w("name_devices", { name: way.hotspot.name, n: way.hotspot.devices.count })
        value: !way.hotspot || way.hotspot.silent ? "" : way.hotspot.state === "starting" ? way.hotspot.w("starting")
             : way.hotspot.state === "stopping" ? way.hotspot.w("stopping") : way.hotspot.state === "off" ? way.hotspot.w("off") : ""
        onClicked: way.opened()
        Spinner { visible: way.moving && !way.hotspot.silent; anchors.verticalCenter: parent.verticalCenter; color: way.t.lo }
        MenuSwitch {
            objectName: "hotspotRowSwitch"
            t: way.t
            visible: way.on
            on: true
            label: way.hotspot ? way.hotspot.w("hotspot") : ""
            onClicked: {
                // The switch goes while it turns off; the row stays.
                row.button.forceActiveFocus(visualFocus ? Qt.TabFocusReason : Qt.MouseFocusReason)
                way.hotspot.turnOff()
            }
        }
        Item { width: 20; height: 16; anchors.verticalCenter: parent.verticalCenter; Icon { x: 2; name: "caret-right"; size: 16; color: way.t.lo } }
    }
    Label {
        visible: !!way.hotspot && way.hotspot.running
        x: 36
        width: 372
        bottomPadding: 4
        text: way.hotspot ? way.hotspot.w("alone") : ""
        px: 12
        lineHeight: 18
        wrapMode: Text.Wrap
        color: way.t.lo
    }
}
