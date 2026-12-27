// This computer's hotspot: turning it on, the code to scan, its name and password, and who is on it.
//
// SPDX-License-Identifier: GPL-3.0-or-later

import QtQuick
import "../parts"

HotspotBase {
    id: page
    property var net: null                  // backend/Network.qml

    readonly property var now: hotspot.situation
    readonly property string can: now ? now.can : ""
    readonly property string wifi: now ? now.wifi : ""
    readonly property string internet: now && ["cable", "phone", "modem"].indexOf(now.internet) >= 0 ? now.internet : "none"
    // Which of the page's faces shows.
    readonly property string face:
        hotspot.silent ? "silent"
        : hotspot.state === "on" || hotspot.state === "starting" || hotspot.state === "stopping" ? hotspot.state
        : can === "no-card" || can === "cannot-share" || can === "wifi-off" || can === "no-service" ? can
        : hotspot.failure !== "" ? "failed"
        : wifi !== "" ? "takes-off" : "off"
    readonly property bool canTurnOn: face === "off" || face === "takes-off" || face === "failed"
    readonly property bool shareable: !!net && net.codeCanJoin

    title: hotspot.w("hotspot")
    under: face === "on" && now ? hotspot.w("internet_" + internet)
         : face !== "off" && face !== "takes-off" ? ""
         : hotspot.reason === "idle" ? hotspot.w("off_idle", { n: hotspot.minutes })
         : hotspot.reason === "sleep" ? hotspot.w("off_sleep")
         : hotspot.reason === "ended" ? hotspot.w("off_ended") : ""

    readonly property string sleeping: hotspot.minutes > 0 ? hotspot.w("idle", { n: hotspot.minutes }) : hotspot.w("idle_never")

    // The control that opened a page, for the keyboard to come back to.
    function opener(name) { return blockedRow.button }

    onFaceChanged: { if (face === "on") hotspot.askCode(); if (face !== "on" && asking !== "name" && asking !== "password") asking = "" }
    Component.onCompleted: if (face === "on") hotspot.askCode()
    // Ask again for a code that did not come.
    onNowChanged: if (face === "on" && hotspot.code === "") hotspot.askCode()
    // The Wi-Fi switch, the cable or the network changed: what the page says may have changed too.
    Connections {
        target: page.net
        ignoreUnknownSignals: true
        function onWifiOnChanged() { page.hotspot.look() }
        function onWifiNameChanged() { page.hotspot.look() }
    }

    tail: Item {
        width: heads.width + (toggle.visible ? toggle.width + 5 : 0)
        height: 40
        Row {
            id: heads
            anchors.verticalCenter: parent.verticalCenter
            spacing: 8
            Label {
                visible: text !== ""
                anchors.verticalCenter: parent.verticalCenter
                text: page.face === "on" ? page.hotspot.w("on") : page.face === "starting" ? page.hotspot.w("starting") : page.face === "stopping" ? page.hotspot.w("stopping") : ""
                px: 12
                color: page.t.lo
            }
            Spinner { visible: page.face === "starting" || page.face === "stopping"; anchors.verticalCenter: parent.verticalCenter; color: page.t.lo }
        }
        MenuSwitch {
            id: toggle
            objectName: "hotspotSwitch"
            anchors.right: parent.right
            anchors.rightMargin: -1
            t: page.t
            visible: page.face === "on" || page.face === "starting" || page.face === "stopping" || page.canTurnOn || page.face === "cannot-share"
            enabled: page.face === "on" || page.canTurnOn && !!page.now
            on: page.face === "on" || page.face === "starting"
            waiting: page.face === "starting" || page.face === "stopping"
            label: page.hotspot.w("hotspot")
            onClicked: if (page.face === "on") page.hotspot.turnOff(); else page.hotspot.turnOn()
        }
    }

    component Ink: Button { t: page.t; ink: true }
    component ShareInstead: Button {
        objectName: "shareInstead"
        t: page.t
        visible: page.shareable
        iconName: "qr-code"
        onClicked: page.requested("share")
    }

    // --- nothing to turn on, or it did not work ---
    Message {
        objectName: "silent"
        visible: page.face === "silent"
        t: page.t; iconName: "warning-circle"; iconColor: page.t.bad
        title: page.hotspot.w("no_answer")
        Ink { objectName: "tryAgain"; text: page.hotspot.w("try_again"); onClicked: page.hotspot.again() }
    }
    Message {
        visible: page.face === "no-service"
        t: page.t; iconName: "warning-circle"; iconColor: page.t.bad
        title: page.hotspot.w("no_service")
        Ink { text: page.hotspot.w("try_again"); onClicked: page.hotspot.again() }
    }
    Message { visible: page.face === "no-card"; t: page.t; iconName: "wifi-x"; title: page.hotspot.sentence("NoCard") }
    Message {
        visible: page.face === "cannot-share"
        t: page.t
        title: page.hotspot.sentence("CannotShare")
        text: page.shareable && page.wifi !== "" ? page.hotspot.w("cannot_share_text") : ""
        ShareInstead { ink: true; visible: page.shareable && page.wifi !== ""; text: page.hotspot.w("share_name", { wifi: page.wifi }) }
    }
    Message {
        visible: page.face === "wifi-off"
        t: page.t; iconName: "wifi-slash"
        title: page.hotspot.w("wifi_off")
        text: page.net && !page.net.canSwitch ? i18n("Wi-Fi is off by a switch or key on this computer.") : page.hotspot.w("wifi_off_text")
        Ink { objectName: "turnOnWifi"; visible: !!page.net && page.net.canSwitch; text: page.hotspot.w("turn_on_wifi"); onClicked: page.net.setWifi(true) }
    }
    Message {
        objectName: "failed"
        visible: page.face === "failed"
        t: page.t; iconName: "warning-circle"; iconColor: page.t.bad
        title: visible ? page.hotspot.sentence(page.hotspot.failure) : ""
        text: page.wifi !== "" ? page.hotspot.w("back_on", { wifi: page.wifi }) : ""
        Ink { objectName: "tryAgain"; text: page.hotspot.w("try_again"); onClicked: page.hotspot.turnOn() }
        ShareInstead { visible: page.shareable && page.wifi !== ""; text: page.hotspot.w("share_instead") }
    }

    // --- off ---
    ListRow {
        visible: page.face === "off"
        t: page.t; line: false; iconName: "broadcast"
        title: page.hotspot.w("offer")
        detail: page.hotspot.w("offer_text")
    }
    Message {
        objectName: "takesOff"
        visible: page.face === "takes-off"
        t: page.t
        title: page.hotspot.w("takes_off", { wifi: page.wifi })
        text: page.hotspot.w("takes_off_" + page.internet)
        extra: Row {
            visible: !!page.now && page.now.meeting
            topPadding: 8
            spacing: 8
            Icon { y: 1; name: "headset"; size: 18; color: page.t.hi }
            Label { text: page.hotspot.w("meeting"); px: 13; color: page.t.hi }
        }
        Ink { objectName: "turnOn"; text: page.hotspot.w("turn_on"); onClicked: page.hotspot.turnOn() }
        ShareInstead { text: page.hotspot.w("share_instead") }
    }

    // --- starting ---
    ListRow {
        visible: page.face === "starting"
        t: page.t; line: false; iconName: "broadcast"
        title: page.hotspot.w("starting_name", { name: page.hotspot.name })
        detail: page.hotspot.w("starting_text")
    }

    // --- on ---
    Item {
        visible: page.face === "on"
        width: 408
        height: 274
        Rectangle {
            id: plate
            width: 260
            height: 260
            radius: 8
            color: "#ffffff"
            Accessible.role: Accessible.Graphic
            Accessible.name: page.hotspot.w("code_label", { name: page.hotspot.name })
            Loader {
                // The barcode module leaves the empty edge a camera needs.
                anchors.fill: parent
                active: page.face === "on" && page.hotspot.code !== ""
                source: "../backend/QrCode.qml"
                onLoaded: item.code = Qt.binding(function () { return page.hotspot.code })
            }
            // The ring lies outside the plate, as on the picture.
            Rectangle {
                readonly property real ratio: Window.window ? Window.window.devicePixelRatio : 1
                anchors.fill: parent; anchors.margins: -border.width; radius: 9; color: "transparent"
                border.width: Math.max(1, Math.floor(ratio)) / ratio; border.color: page.t.ui
            }
        }
        Column {
            x: 276
            width: 132
            anchors.verticalCenter: plate.verticalCenter
            Label { width: parent.width; text: page.hotspot.w("scan"); px: 16; lineHeight: 22; font.weight: Font.DemiBold; wrapMode: Text.Wrap; color: page.t.hi }
            Label { width: parent.width; topPadding: 6; text: page.hotspot.w("scan_text"); px: 13; lineHeight: 19; wrapMode: Text.Wrap; color: page.t.lo }
        }
    }

    HotspotNames {
        id: names
        visible: ["off", "takes-off", "starting", "on", "stopping"].indexOf(page.face) >= 0
        canChange: page.face === "off" || page.face === "takes-off" || page.face === "on"
        t: page.t
        hotspot: page.hotspot
        page: page
    }
    HotspotDevices { id: devices; visible: page.face === "on"; t: page.t; hotspot: page.hotspot; page: page }

    // The blocked ones: here when there is nothing else to list, else on their own page.
    readonly property bool blockedHere: face === "on" && hotspot.devices.count === 0 && hotspot.blocked.count > 0
    HotspotBlocked { visible: page.blockedHere; t: page.t; hotspot: page.hotspot; page: page }
    ListRow {
        id: blockedRow
        objectName: "blockedRow"
        visible: hotspot.blocked.count > 0 && (page.face === "off" || page.face === "takes-off" || page.face === "on" && !page.blockedHere)
        t: page.t
        pressable: true
        iconName: "prohibit"
        title: page.hotspot.w("blocked_count", { n: page.hotspot.blocked.count })
        detail: page.hotspot.w(page.hotspot.blocked.count === 1 ? "blocked_text_one" : "blocked_text")
        onClicked: page.requested("hotspotdevices")
        Item { width: 20; height: 16; anchors.verticalCenter: parent.verticalCenter; Icon { x: 2; name: "caret-right"; size: 16; color: page.t.lo } }
    }
    Note {
        visible: names.visible && !page.blockedHere
        t: page.t
        text: page.face === "takes-off" ? page.hotspot.w("join_with")
            : page.face === "on" && page.hotspot.devices.count > 0 || page.face === "stopping" ? page.hotspot.w("alone")
            : page.sleeping + " " + page.hotspot.w("alone")
    }
}
