// What the two pages about the hotspot have in common: they read it while they show, ask one question at a time,
// and leave no password behind.
//
// SPDX-License-Identifier: GPL-3.0-or-later

import QtQuick

Page {
    id: page
    required property var hotspot           // backend/Hotspot.qml
    property string asking                  // the question that is open
    property Item asker                     // what opened it, for the keyboard to come back to
    property bool byKeyboard: false
    onAskingChanged: hotspot.saveError = ""

    function ask(question, from) {
        asker = from
        byKeyboard = from.visualFocus
        asking = question
    }
    function closeQuestion() {
        asking = ""
        backTo.restart()
    }
    // A row went away, perhaps with the keyboard in it.
    function rowLeft() { backTo.restart() }
    Timer {
        id: backTo
        interval: 0
        onTriggered: {
            if (page.asking !== "" || !page.Window.window) return
            for (var up = page.Window.window.activeFocusItem; up; up = up.parent) if (up === page && page.Window.window.activeFocusItem.visible && page.Window.window.activeFocusItem !== page) return
            var to = page.asker && page.asker.visible ? page.asker : page.backButton
            to.forceActiveFocus(page.byKeyboard ? Qt.TabFocusReason : Qt.OtherFocusReason)
        }
    }
    Keys.onEscapePressed: event => { if (asking !== "") closeQuestion(); else event.accepted = false }

    // Every three seconds, and only while the page shows.
    Timer {
        running: page.visible
        interval: 3000
        repeat: true
        triggeredOnStart: true
        onTriggered: page.hotspot.look()
    }
    Component.onCompleted: { hotspot.take(page); hotspot.readBlocked() }
    Component.onDestruction: if (hotspot) hotspot.leave(page)
    Connections {
        target: page.hotspot
        function onSaved() { if (page.asking !== "") page.closeQuestion() }
        function onSaid(text) { page.Accessible.announce(text) }
    }
}
