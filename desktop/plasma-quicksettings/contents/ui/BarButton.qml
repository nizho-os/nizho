// The one button on the bar: what the network, sound and battery are doing, with Caps Lock and the keyboard
// layout when they matter. Icons take the bar's own text colour.
//
// SPDX-License-Identifier: GPL-3.0-or-later

import QtQuick
import "MenuText.js" as M
import "parts"

Press {
    id: button
    property color ink
    property color warn
    property color focusColor
    property bool open: false
    property var net: null
    property var sound: null
    property var battery: null
    property bool caps: false
    property bool showPercent: false
    property string layoutCode: ""

    readonly property bool hasBattery: !!battery && battery.present
    readonly property bool low: M.low(battery)

    // What the icons show, in words, for a screen reader.
    Accessible.description: [
        !net ? "" : net.wired ? i18n("Cable connected")
            : !net.hasWifi ? (net.hasWired ? i18n("Cable not connected") : i18n("No network adapter found"))
            : !net.wifiOn ? i18n("Wi-Fi off")
            : net.wifiName === "" ? i18n("Wi-Fi not connected") : i18n("Wi-Fi: %1", M.plain(net.wifiName) || i18n("Unnamed network")),
        !sound || !sound.hasOutput ? i18n("No sound output") : sound.muted ? i18n("Sound muted") : i18n("Volume %1%", sound.percent),
        !hasBattery ? "" : battery.charging ? i18n("Battery %1%, charging", battery.percent) : i18n("Battery %1%", battery.percent),
        caps ? i18n("Caps Lock on") : "",
        layoutCode !== "" ? i18n("Keyboard layout %1", layoutCode) : ""
    ].filter(function (s) { return s !== "" }).join(". ")

    implicitWidth: row.width + 20
    implicitHeight: 32

    Rectangle {
        anchors.fill: parent
        radius: height / 2
        color: button.open || button.hovered ? Qt.rgba(button.ink.r, button.ink.g, button.ink.b, 0.14) : "transparent"
        border.width: button.visualFocus ? 2 : 0
        border.color: button.focusColor
    }
    Row {
        id: row
        anchors.centerIn: parent
        spacing: 10
        Label { visible: text !== ""; anchors.verticalCenter: parent.verticalCenter; text: button.layoutCode; px: 13; font.weight: Font.Medium; color: button.ink }
        Icon { objectName: "caps"; visible: button.caps; anchors.verticalCenter: parent.verticalCenter; name: "arrow-fat-line-up"; size: 18; color: button.ink }
        Icon { objectName: "network"; anchors.verticalCenter: parent.verticalCenter; name: M.network(button.net); size: 18; color: button.ink }
        Icon { objectName: "sound"; anchors.verticalCenter: parent.verticalCenter; name: M.sound(button.sound); size: 18; color: button.ink }
        Row {
            visible: button.hasBattery
            anchors.verticalCenter: parent.verticalCenter
            spacing: 5
            Icon { objectName: "battery"; anchors.verticalCenter: parent.verticalCenter; name: button.hasBattery ? M.battery(button.battery) : ""; size: 20; color: button.low ? button.warn : button.ink }
            // The number appears by itself when the battery is low, or always when asked for on the Battery page.
            Label { objectName: "percent"; visible: button.low || button.showPercent; anchors.verticalCenter: parent.verticalCenter; text: button.hasBattery ? button.battery.percent + "%" : ""; px: 13; font.weight: Font.Medium; color: button.ink }
        }
    }
}
