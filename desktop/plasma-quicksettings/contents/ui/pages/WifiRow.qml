// A network that can be joined and, once it was picked, the field for its password right under it.
//
// SPDX-License-Identifier: GPL-3.0-or-later

import QtQuick
import QtQuick.Templates as T
import "../MenuText.js" as M
import "../parts"

Item {
    id: net
    required property Item page             // WifiPage.qml: what is opened, and what was typed
    required property var model
    readonly property Theme t: page.t
    readonly property string name: page.src.name(model)
    readonly property bool asking: page.openName === name && page.openKind === page.src.kind(model) && page.openPoint === page.src.point(model) && page.src.asks(model)
    // The field closed because this one stands in the place of the network it was for.
    readonly property bool changed: !!page.changed && page.changed.name === name && (page.changed.kind !== page.src.kind(model) || page.changed.point !== page.src.point(model))
    readonly property bool needsPassword: !page.src.saved(model) && (page.src.asks(model) || page.src.needsMore(model))

    width: 408
    implicitHeight: asking ? 120 : row.implicitHeight
    height: implicitHeight

    function choose() {
        page.changed = null
        if (page.src.saved(model)) page.src.activate(model)
        else if (page.src.needsMore(model)) page.requested("address:" + page.address)
        else if (page.src.asks(model)) page.ask(asking ? "" : name, model)
        else { page.src.join(model, ""); page.closeOthers() }
    }
    function send() {
        if (!asking || field.text.length < 5) return
        page.src.join(model, field.text)
        page.ask("")
        page.closeOthers()
    }
    // The list is made anew when the signals change its order: what was typed stays, and so does the cursor's place.
    onAskingChanged: begin()
    Component.onCompleted: if (asking) begin()
    function begin() {
        field.text = asking ? page.typed : ""
        field.shown = false
        if (asking) field.forceActiveFocus()
    }

    Rectangle { visible: net.asking; x: -6; y: 4; width: 420; height: 108; radius: 8; color: net.t.tile }
    Loader {
        id: flags
        active: net.page.src.unsure(net.model)
        source: "../backend/WifiFlags.qml"
        onLoaded: item.point = Qt.binding(function () { return net.page.src.point(net.model) })
    }
    ShortRow {
        id: row
        objectName: "network"
        readonly property string name: net.name
        t: net.t
        y: net.asking ? 4 : 0
        width: 408
        height: net.asking ? 56 : implicitHeight
        iconName: M.wifiBars(net.page.src.strength(net.model))
        title: net.page.called(net.name)
        detail: net.asking ? i18n("Type the password for this network.")
            : net.changed ? (net.page.src.asks(net.model) ? i18n("This network changed. Type the password again.") : i18n("This network changed."))
            : net.page.src.failed === net.name ? i18n("Could not connect") : ""
        value: net.page.src.open(net.model) || flags.item && flags.item.open ? i18n("No password")
             : net.page.src.unsure(net.model) ? i18n("Security not known") : ""
        spoken: net.needsPassword ? i18n("Needs a password") : ""
        onClicked: net.choose()
        onActiveFocusChanged: if (activeFocus) net.page.at = net.name
    }
    Item {
        visible: net.asking
        x: 36
        y: 60
        width: 372
        height: 40
        Rectangle {
            y: 2
            width: parent.width - join.width - 8
            height: 36
            radius: 8
            color: net.t.bg
            border.width: field.activeFocus ? 2 : 1
            border.color: field.activeFocus ? net.t.ok : net.t.knobEdge
            T.TextField {
                id: field
                objectName: "password"
                property bool shown: false
                anchors { fill: parent; leftMargin: 11; rightMargin: 40 }
                verticalAlignment: TextInput.AlignVCenter
                font.pixelSize: shown ? 14 : 20         // dots of 6 px, as drawn
                color: net.t.hi
                selectionColor: net.t.ok
                selectedTextColor: net.t.okInk
                echoMode: shown ? TextInput.Normal : TextInput.Password
                passwordCharacter: "\u2022"
                // No input method, prediction or learning for a password.
                inputMethodHints: Qt.ImhHiddenText | Qt.ImhSensitiveData | Qt.ImhNoPredictiveText | Qt.ImhNoAutoUppercase
                Accessible.name: i18n("Password for %1", net.page.called(net.name))
                Accessible.passwordEdit: true
                onTextEdited: net.page.typed = text
                onAccepted: net.send()
                Keys.onEscapePressed: { net.page.at = net.name; net.page.ask("") }
            }
            Press {
                objectName: "showPassword"
                anchors { right: parent.right; verticalCenter: parent.verticalCenter }
                width: 40
                height: 40
                label: field.shown ? i18n("Hide the password") : i18n("Show the password")
                onClicked: field.shown = !field.shown
                Icon { anchors.centerIn: parent; name: field.shown ? "eye-slash" : "eye"; size: 18; color: net.t.lo }
                FocusRing { t: net.t; visible: parent.visualFocus }
            }
        }
        Button {
            id: join
            objectName: "connect"
            t: net.t
            anchors.right: parent.right
            ink: true
            enabled: field.text.length >= 5
            text: i18n("Connect")
            onClicked: net.send()
        }
    }
}
