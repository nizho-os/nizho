// Wi-Fi and cable: what is in use, the other networks, joining one, a code to share the current one, VPN and
// airplane mode. Without a Wi-Fi card the page is about the cable.
//
// `src` is backend/WifiList.qml, loaded with the page. Network names are only ever shown, never put into
// a command.
//
// SPDX-License-Identifier: GPL-3.0-or-later

import QtQuick
import QtQuick.Templates as T
import "../MenuText.js" as M
import "../parts"

Page {
    id: page
    property var net: null                  // backend/Network.qml
    property var src: loader.item
    property string openName                // the row that is opened
    property bool details: false            // the network in use, opened
    property bool sharing: false

    readonly property bool cable: !!net && !net.hasWifi
    readonly property bool wifiOn: !!net && net.hasWifi && net.wifiOn

    title: sharing ? i18n("Share this Wi-Fi") : cable ? i18n("Cable") : i18n("Wi-Fi")
    settingsLabel: i18n("Internet settings")
    address: "Wi-Fi"

    function stopSharing() { sharing = false; src.code = "" }

    Loader { id: loader; source: "../backend/WifiList.qml" }
    // Look for networks while the page shows, and only then.
    Timer {
        running: page.visible && page.wifiOn && !!page.src
        interval: 15000
        repeat: true
        triggeredOnStart: true
        onTriggered: page.src.scan()
    }

    tail: MenuSwitch {
        objectName: "wifiSwitch"
        t: page.t
        visible: !page.sharing && !!page.net && page.net.hasWifi
        enabled: !!page.net && page.net.canSwitch
        on: page.wifiOn
        label: i18n("Wi-Fi")
        onClicked: page.net.setWifi(!page.net.wifiOn)
    }

    // --- the code to scan ---
    Column {
        visible: page.sharing
        width: 408
        spacing: 8
        Label { width: parent.width; visible: !page.src || page.src.code === ""; height: 40; text: i18n("Waiting for the password"); px: 12; color: page.t.lo }
        Rectangle {
            visible: !!page.src && page.src.code !== ""
            anchors.horizontalCenter: parent.horizontalCenter
            width: 260
            height: 260
            radius: 8
            color: "#ffffff"
            Loader {
                anchors { fill: parent; margins: 16 }
                active: page.sharing && !!page.src && page.src.code !== ""
                source: "../backend/QrCode.qml"
                onLoaded: item.code = Qt.binding(function () { return page.src.code })
            }
        }
        Label { width: parent.width; text: i18n("Scan with the phone's camera. Anyone who scans this code can join this Wi-Fi."); px: 12; lineHeight: 18; wrapMode: Text.Wrap; color: page.t.lo; bottomPadding: 12 }
    }

    // --- in use ---
    Column {
        visible: !page.sharing
        width: 408
        Repeater {
            model: page.src ? page.src.networks : null
            delegate: Column {
                id: current
                required property var model
                readonly property bool wifi: page.src.isWifi(model)
                readonly property bool mine: (wifi || page.src.isWired(model)) && page.src.inUse(model)
                property double last: -1
                property double lastUp: 0
                property string speed
                visible: mine
                width: 408
                onMineChanged: { page.src.watchSpeed(model, mine); last = -1; speed = "" }
                Component.onCompleted: if (mine) page.src.watchSpeed(model, true)
                Component.onDestruction: if (mine && page.src) page.src.watchSpeed(model, false)
                Timer {
                    running: current.mine && page.visible
                    interval: 2000
                    repeat: true
                    onTriggered: {
                        var rx = page.src.received(current.model), tx = page.src.sent(current.model)
                        if (current.last >= 0 && rx >= current.last)
                            current.speed = i18n("%1 down, %2 up.", M.rate((rx - current.last) / 2), M.rate((tx - current.lastUp) / 2))
                        current.last = rx
                        current.lastUp = tx
                    }
                }
                ListRow {
                    objectName: "current"
                    t: page.t
                    line: false
                    iconName: current.wifi ? M.wifiBars(page.src.strength(current.model)) : "network"
                    title: page.src.name(current.model)
                    detail: current.speed ? i18n("Connected. %1", current.speed) : i18n("Connected")
                    Button {
                        objectName: "share"
                        t: page.t
                        visible: current.wifi && !page.src.needsMore(current.model)
                        iconName: "qr-code"
                        text: i18n("Share")
                        onClicked: { page.sharing = true; page.src.share(current.model) }
                    }
                    Press {
                        objectName: "expand"
                        width: 40
                        height: 40
                        label: page.details ? i18n("Hide the details") : i18n("Show the details")
                        onClicked: page.details = !page.details
                        Icon { anchors.centerIn: parent; name: page.details ? "caret-up" : "caret-down"; size: 16; color: page.t.lo }
                        FocusRing { t: page.t; visible: parent.visualFocus }
                    }
                }
                Rectangle {
                    visible: page.details
                    width: 408
                    height: facts.height + 16
                    radius: 8
                    color: page.t.tile
                    Column {
                        id: facts
                        x: 12
                        y: 8
                        width: 384
                        component Fact: Item {
                            property string name
                            property string value
                            visible: name !== "" && value !== ""
                            width: 384
                            height: 22
                            Accessible.role: Accessible.StaticText
                            Accessible.name: name + ": " + value
                            Label { width: 160; text: parent.name; px: 12; color: page.t.lo; height: 22 }
                            Label { x: 160; width: 224; horizontalAlignment: Text.AlignRight; text: parent.value; px: 12; color: page.t.hi; height: 22 }
                        }
                        Fact {
                            name: current.wifi ? i18n("Signal") : ""
                            value: page.src.strength(current.model) > 66 ? i18n("Strong") : page.src.strength(current.model) > 33 ? i18n("Fair") : i18n("Weak")
                        }
                        // What KDE's own popup lists, in its words.
                        Repeater {
                            model: page.details ? page.src.facts(current.model) : null
                            delegate: Fact {
                                required property var model
                                name: page.src.factName(model)
                                value: page.src.factValue(model)
                            }
                        }
                    }
                }
                Row {
                    visible: page.details
                    height: visible ? 48 : 0
                    spacing: 8
                    Button { t: page.t; y: 4; text: i18n("Disconnect"); onClicked: page.src.disconnect(current.model) }
                    Button {
                        objectName: "forget"
                        property bool sure: false
                        t: page.t
                        y: 4
                        text: sure ? i18n("Forget this network?") : i18n("Forget")
                        onClicked: if (sure) page.src.forget(current.model); else sure = true
                        onVisibleChanged: sure = false
                    }
                    Button { t: page.t; y: 4; text: i18n("Edit"); onClicked: page.requested("address:" + page.address) }
                }
            }
        }
    }

    ListRow {
        t: page.t
        visible: !page.sharing && page.cable
        line: false
        iconName: "wifi-x"
        title: i18n("No Wi-Fi card found")
        detail: i18n("Without one there are no networks to join.")
    }

    // --- the others ---
    Heading { t: page.t; visible: !page.sharing && page.wifiOn; text: i18n("Other networks") }
    Label {
        visible: !page.sharing && !!page.net && page.net.hasWifi && !page.net.wifiOn
        width: 408
        height: 44
        px: 12
        color: page.t.lo
        text: page.net && !page.net.canSwitch ? i18n("Wi-Fi is off by a switch or key on this computer.") : i18n("Wi-Fi is off. Turn it on to see networks.")
    }
    Column {
        visible: !page.sharing && page.wifiOn
        width: 408
        Repeater {
            model: page.src ? page.src.networks : null
            delegate: Column {
                id: other
                required property var model
                readonly property string name: page.src.name(model)
                readonly property bool mine: page.src.isWifi(model) && !page.src.inUse(model)
                readonly property bool asking: mine && page.openName === name
                visible: mine
                width: 408

                function choose() {
                    if (page.src.saved(model)) page.src.activate(model)
                    else if (page.src.open(model)) page.src.join(model, "")
                    else if (page.src.needsMore(model)) page.requested("address:" + page.address)
                    else page.openName = asking ? "" : name
                }
                function send() {
                    if (field.text.length < 5) return
                    page.src.join(model, field.text)
                    page.openName = ""
                }
                onAskingChanged: if (asking) field.forceActiveFocus(); else { field.text = ""; field.shown = false }

                ListRow {
                    objectName: "other"
                    t: page.t
                    line: other.y > 0
                    pressable: true
                    iconName: M.wifiBars(page.src.strength(other.model))
                    title: other.name
                    detail: page.src.busy(other.model) ? i18n("Connecting")
                          : page.src.failed === other.name ? i18n("Could not connect")
                          : other.asking ? i18n("Type the password for this network.")
                          : page.src.saved(other.model) ? i18n("Saved") : ""
                    value: page.src.open(other.model) ? i18n("No password") : ""
                    onClicked: other.choose()
                    Item {
                        visible: !page.src.open(other.model)
                        width: 16
                        height: 16
                        Accessible.role: Accessible.StaticText
                        Accessible.name: i18n("Needs a password")
                        Icon { name: "lock-simple"; size: 16; color: page.t.lo }
                    }
                }
                Item {
                    visible: other.asking
                    width: 408
                    height: 48
                    Rectangle {
                        x: 36
                        y: 4
                        width: parent.width - 36 - join.width - 8
                        height: 36
                        radius: 8
                        color: page.t.bg
                        border.width: field.activeFocus ? 2 : 1
                        border.color: field.activeFocus ? page.t.ok : page.t.knobEdge
                        T.TextField {
                            id: field
                            objectName: "password"
                            property bool shown: false
                            anchors { fill: parent; leftMargin: 10; rightMargin: 40 }
                            verticalAlignment: TextInput.AlignVCenter
                            font.pixelSize: 14
                            color: page.t.hi
                            selectionColor: page.t.ok
                            selectedTextColor: page.t.okInk
                            echoMode: shown ? TextInput.Normal : TextInput.Password
                            // No input method, prediction or learning for a password.
                            inputMethodHints: Qt.ImhHiddenText | Qt.ImhSensitiveData | Qt.ImhNoPredictiveText | Qt.ImhNoAutoUppercase
                            Accessible.name: i18n("Password for %1", other.name)
                            Accessible.passwordEdit: true
                            onAccepted: other.send()
                            Keys.onEscapePressed: page.openName = ""
                        }
                        Press {
                            anchors { right: parent.right; verticalCenter: parent.verticalCenter }
                            width: 40
                            height: 40
                            label: field.shown ? i18n("Hide the password") : i18n("Show the password")
                            onClicked: field.shown = !field.shown
                            Icon { anchors.centerIn: parent; name: field.shown ? "eye-slash" : "eye"; size: 18; color: page.t.lo }
                            FocusRing { t: page.t; visible: parent.visualFocus }
                        }
                    }
                    Button {
                        id: join
                        t: page.t
                        anchors.right: parent.right
                        y: 2
                        ink: true
                        enabled: field.text.length >= 5
                        text: i18n("Connect")
                        onClicked: other.send()
                    }
                }
            }
        }
    }

    Heading { t: page.t; visible: !page.sharing; text: i18n("More") }
    HotspotSlot {}
    Column {
        id: more
        visible: !page.sharing
        width: 408
        Repeater {
            model: page.src ? page.src.networks : null
            delegate: ListRow {
                id: vpn
                required property var model
                visible: page.src.isVpn(model)
                t: page.t
                line: y > 0
                iconName: "globe-simple"
                title: page.src.name(model)
                detail: page.src.busy(model) ? i18n("Connecting") : ""
                MenuSwitch {
                    t: page.t
                    on: page.src.inUse(vpn.model)
                    label: page.src.name(vpn.model)
                    onClicked: if (on) page.src.disconnect(vpn.model); else page.src.activate(vpn.model)
                }
            }
        }
        ListRow {
            objectName: "airplane"
            t: page.t
            line: y > 0
            iconName: "airplane-tilt"
            title: i18n("Airplane mode")
            MenuSwitch {
                t: page.t
                on: !!page.src && page.src.airplane
                label: i18n("Airplane mode")
                onClicked: page.src.setAirplane(!page.src.airplane)
            }
        }
    }
}
