// One switch of the system, as it really is. `actual` is only ever what the system reports; asking for a change
// does not move it. If the system has not reported the asked state in time, the switch counts as failed.
//
// SPDX-License-Identifier: GPL-3.0-or-later

import QtQuick

Item {
    id: state

    property bool available: false
    property bool actual: false
    // How long the system gets to report the asked state.
    property int timeout: 8000
    readonly property bool pending: internal.pending
    readonly property bool failed: internal.failed
    readonly property bool on: available && actual

    function request(target) {
        if (!available || internal.pending || target === actual)
            return false
        internal.failed = false
        internal.target = target
        internal.pending = true
        wait.restart()
        return true
    }
    // The command that should have made the change reported an error.
    function fail() {
        if (!internal.pending)
            return
        internal.pending = false
        internal.failed = true
        wait.stop()
    }

    onActualChanged: {
        if (internal.pending && actual === internal.target) {
            internal.pending = false
            wait.stop()
        }
        internal.failed = false
    }
    onAvailableChanged: if (!available) { internal.pending = false; internal.failed = false; wait.stop() }

    QtObject {
        id: internal
        property bool pending: false
        property bool failed: false
        property bool target: false
    }
    Timer { id: wait; interval: state.timeout; onTriggered: state.fail() }
}
