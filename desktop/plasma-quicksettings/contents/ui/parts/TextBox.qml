// A line to type in. `secret` hides it until the eye is pressed, and keeps input methods from learning it.
//
// SPDX-License-Identifier: GPL-3.0-or-later

import QtQuick
import QtQuick.Templates as T

Rectangle {
    id: box
    required property Theme t
    property alias text: field.text
    property alias field: field
    property string label
    property bool secret: false
    property string showLabel
    property string hideLabel

    signal accepted()
    signal givenUp()

    implicitWidth: 372
    implicitHeight: 36
    radius: 8
    color: t.bg
    border.width: field.activeFocus ? 2 : 1
    border.color: field.activeFocus ? t.ok : t.knobEdge

    T.TextField {
        id: field
        objectName: "field"
        property bool shown: false
        anchors { fill: parent; leftMargin: 10; rightMargin: box.secret ? 40 : 10 }
        verticalAlignment: TextInput.AlignVCenter
        font.pixelSize: 14
        color: box.t.hi
        selectionColor: box.t.ok
        selectedTextColor: box.t.okInk
        selectByMouse: true
        echoMode: box.secret && !shown ? TextInput.Password : TextInput.Normal
        inputMethodHints: box.secret ? Qt.ImhHiddenText | Qt.ImhSensitiveData | Qt.ImhNoPredictiveText | Qt.ImhNoAutoUppercase : Qt.ImhNone
        Accessible.name: box.label
        Accessible.passwordEdit: box.secret
        onAccepted: box.accepted()
        Keys.onEscapePressed: box.givenUp()
    }
    Press {
        visible: box.secret
        anchors { right: parent.right; verticalCenter: parent.verticalCenter }
        width: 40
        height: 40
        label: field.shown ? box.hideLabel : box.showLabel
        onClicked: field.shown = !field.shown
        Icon { anchors.centerIn: parent; name: field.shown ? "eye-slash" : "eye"; size: 18; color: box.t.lo }
        FocusRing { t: box.t; visible: parent.visualFocus }
    }
}
