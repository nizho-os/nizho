// Who is using the camera, microphone or screen, from nizho-privacy-dots (CaptureSource.qml). When it is not
// running, or says its last look failed, `available` is false: that is "unknown", never "no use".
//
// SPDX-License-Identifier: GPL-3.0-or-later

import QtQuick
import "PrivacyMath.js" as PrivacyMath

Item {
    id: data

    readonly property bool available: source.known
    // The detector is there, whether or not it has a reading.
    readonly property bool running: source.watcher.registered
    readonly property var captures: available ? PrivacyMath.parse(source.text) : []
    property var rows: PrivacyMath.step({}, [], 0).rows
    property var history: ({})

    function update() {
        if (!available) {
            history = {}
            rows = PrivacyMath.step({}, [], 0).rows
            later.stop()
            return
        }
        var r = PrivacyMath.step(history, captures, Date.now())
        history = r.history
        rows = r.rows
        if (r.wait > 0) {
            later.interval = r.wait + 20
            later.restart()
        } else {
            later.stop()
        }
    }
    onCapturesChanged: update()
    onAvailableChanged: update()

    Timer { id: later; onTriggered: data.update() }
    CaptureSource { id: source }
}
