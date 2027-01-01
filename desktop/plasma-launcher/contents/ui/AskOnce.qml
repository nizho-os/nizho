/*
    A button that asks before it does something that cannot be undone, in its own place: the first press puts the question
    there, the second one answers it. A double click is not an answer. As Forget on the Wi-Fi page of the top bar's menu.

    SPDX-License-Identifier: GPL-3.0-or-later
*/

import QtQuick

QtObject {
    id: ask

    property bool sure: false
    signal agreed()

    readonly property Timer read: Timer { interval: 500 }

    function press() {
        if (!sure) {
            sure = true
            read.restart()
        } else if (!read.running) {
            sure = false
            agreed()
        }
    }
}
