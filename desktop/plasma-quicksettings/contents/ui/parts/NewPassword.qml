// The question before this computer makes up a new password for the hotspot.
//
// SPDX-License-Identifier: GPL-3.0-or-later

import QtQuick

Message {
    id: question
    required property var hotspot
    required property var page

    boxed: true
    iconName: "key"
    title: hotspot.w("change_password_ask")
    text: hotspot.w(hotspot.state === "on" ? "restart" : "restart_off") + " " + hotspot.w("made_up")
    extra: Trouble { t: question.t; hotspot: question.hotspot; word: question.hotspot.saveError; width: parent.width; topPadding: 6 }
    Component.onCompleted: keep.forceActiveFocus(Qt.OtherFocusReason)

    Button {
        objectName: "makeUp"
        t: question.t
        ink: true
        enabled: !question.hotspot.changing
        text: question.hotspot.w(question.hotspot.changing ? "changing" : "change")
        onClicked: question.hotspot.newPassword()
    }
    Button { id: keep; objectName: "keep"; t: question.t; text: question.hotspot.w("keep"); onClicked: question.page.closeQuestion() }
}
