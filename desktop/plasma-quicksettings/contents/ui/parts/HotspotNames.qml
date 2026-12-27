// The hotspot's name and password side by side, and the question that changes one of them.
//
// SPDX-License-Identifier: GPL-3.0-or-later

import QtQuick

Column {
    id: names
    required property Theme t
    required property var hotspot
    required property var page              // `asking`: "name" or "password" while one is being changed
    property bool canChange: true

    readonly property bool secretShown: hotspot.password !== ""
    readonly property string asking: canChange && (page.asking === "name" || page.asking === "password") ? page.asking : ""
    readonly property Item nameButton: namePencil
    readonly property Item passwordButton: passwordPencil

    width: 408
    // Made anew for each question: what was typed for one is not the start of the other.
    onAskingChanged: { asker.active = false; asker.active = asking !== "" }
    onCanChangeChanged: if (!canChange && (page.asking === "name" || page.asking === "password")) page.asking = ""

    component Mark: Press {
        id: mark
        property string iconName
        width: 34
        height: 40
        Rectangle { anchors.centerIn: parent; width: 32; height: 32; radius: 16; color: mark.hovered ? names.t.btn : "transparent" }
        Icon { anchors.centerIn: parent; name: mark.iconName; size: 18; color: names.t.hi }
        FocusRing { t: names.t; anchors.margins: 1; radius: 16; visible: mark.visualFocus }
    }

    Item {
        width: 408
        height: Math.max(56, first.height + 16, second.height + 16)
        Line { t: names.t; width: parent.width }
        Hairline { x: 204; upright: true; height: parent.height; color: names.t.sub }
        Column {
            id: first
            anchors.verticalCenter: parent.verticalCenter
            width: names.canChange ? 152 : 192
            Label { width: parent.width; text: names.hotspot.w("name"); px: 12; color: names.t.lo }
            Label { objectName: "hotspotName"; width: parent.width; text: names.hotspot.name; font.weight: Font.Medium; wrapMode: Text.Wrap; maximumLineCount: 3; color: names.t.hi }
        }
        Mark {
            id: namePencil
            objectName: "changeName"
            visible: names.canChange
            anchors.verticalCenter: parent.verticalCenter
            x: 164
            iconName: "pencil-simple"
            enabled: names.hotspot.name !== ""
            label: names.hotspot.w("change_name")
            onClicked: names.page.asking = names.page.asking === "name" ? "" : "name"
        }
        Column {
            id: second
            anchors.verticalCenter: parent.verticalCenter
            x: 219
            width: (names.canChange ? 350 : 384) - x
            Label { width: parent.width; text: names.hotspot.w("password"); px: 12; color: names.t.lo }
            Label {
                objectName: "hotspotPassword"
                width: parent.width
                text: names.secretShown ? names.hotspot.password : "\u2022".repeat(12)
                font.weight: Font.Medium
                wrapMode: Text.Wrap
                color: names.t.hi
                Accessible.role: Accessible.StaticText
                // Dots are not worth reading out.
                Accessible.name: names.secretShown ? text : names.hotspot.w("password")
            }
        }
        Mark {
            objectName: "showPassword"
            anchors.verticalCenter: parent.verticalCenter
            x: names.canChange ? 346 : 380
            iconName: names.secretShown ? "eye-slash" : "eye"
            label: names.secretShown ? names.hotspot.w("hide_password") : names.hotspot.w("show_password")
            onClicked: if (names.secretShown) names.hotspot.hidePassword(); else names.hotspot.askPassword()
        }
        Mark {
            id: passwordPencil
            objectName: "changePassword"
            visible: names.canChange
            anchors.verticalCenter: parent.verticalCenter
            x: 380
            iconName: "pencil-simple"
            label: names.hotspot.w("change_password")
            onClicked: names.page.asking = names.page.asking === "password" ? "" : "password"
        }
    }

    Loader {
        id: asker
        active: false
        visible: active
        width: 408
        sourceComponent: Message {
            id: question
            readonly property bool secret: names.asking === "password"
            // The service decides; this only keeps the button from sending what it would refuse.
            readonly property bool fits: secret ? /^[ -~]{8,63}$/.test(typed.text) : typed.text !== "" && typed.text.trim() === typed.text && typed.text !== names.hotspot.name
            t: names.t
            boxed: true
            iconName: secret ? "key" : "pencil-simple"
            title: names.hotspot.w(secret ? "new_password" : "new_name")
            text: names.hotspot.w(secret ? "password_rule" : "name_rule") + " " + names.hotspot.w(names.hotspot.state === "on" ? "restart" : "restart_off")
            function send() {
                if (!fits || names.hotspot.changing) return
                if (secret) names.hotspot.setPassword(typed.text)
                else names.hotspot.setName(typed.text)
            }
            Component.onCompleted: { typed.text = secret ? "" : names.hotspot.name; typed.field.selectAll(); typed.field.forceActiveFocus() }
            extra: [
                Item {
                    width: parent.width
                    height: 46
                    TextBox {
                        id: typed
                        y: 8
                        width: parent.width
                        t: names.t
                        secret: question.secret
                        label: question.title
                        showLabel: names.hotspot.w("show_password")
                        hideLabel: names.hotspot.w("hide_password")
                        onAccepted: question.send()
                        onGivenUp: names.page.closeQuestion()
                    }
                },
                Trouble { t: names.t; hotspot: names.hotspot; word: names.hotspot.saveError; width: parent.width; topPadding: 4 }
            ]
            Button { objectName: "change"; t: names.t; ink: true; enabled: question.fits && !names.hotspot.changing; text: names.hotspot.w(names.hotspot.changing ? "changing" : "change"); onClicked: question.send() }
            Button { objectName: "keep"; t: names.t; text: names.hotspot.w("keep"); onClicked: names.page.closeQuestion() }
        }
    }
    Item { width: 1; height: 12; visible: asker.active }
}
