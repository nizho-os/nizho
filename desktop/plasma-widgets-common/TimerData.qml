// A countdown that survives suspend and a restart of the desktop shell: it stores the moment it ends, not the
// seconds that have passed. It does not wake a sleeping computer: a timer that ends during sleep is reported
// when the computer wakes, with the time it ended.
//
// SPDX-License-Identifier: GPL-3.0-or-later

import QtQuick
import "TimerMath.js" as TimerMath

Item {
    id: timer

    // Where the state is kept (the widget's configuration): timerState, timerMinutes, timerEnd, timerLeft,
    // timerStamp. Times are milliseconds since 1970, kept as text: they do not fit an int.
    required property var store
    // The wall clock, in milliseconds; tests pass their own.
    property var clock: function () { return Date.now() }
    // Whether anyone can see the countdown. If not, it only looks now and then whether the time is up.
    property bool shown: true
    onShownChanged: if (shown) tick()
    signal finished(real endedAt, int minutes)

    // "idle", "run", "pause" or "done". A state whose number is damaged is idle, ready to start again.
    readonly property string phase: {
        var needs = { run: store.timerEnd, pause: store.timerLeft, done: store.timerStamp }[store.timerState]
        return needs !== undefined && !isNaN(TimerMath.kept(needs)) ? store.timerState : "idle"
    }
    readonly property int minutes: Math.max(1, Math.min(600, store.timerMinutes || 25))
    property real now: clock()
    readonly property real leftMs: phase === "run" ? TimerMath.left(Number(store.timerEnd), now, minutes)
                                 : phase === "pause" ? Math.min(Number(store.timerLeft), minutes * 60000)
                                 : phase === "done" ? 0 : minutes * 60000
    // When it will end (run), was paused (pause) or ended (done).
    readonly property real stamp: phase === "run" ? Number(store.timerEnd) : Number(store.timerStamp)

    function start() {
        now = clock()
        store.timerEnd = String(now + minutes * 60000)
        store.timerState = "run"
    }
    function pause() {
        tick()
        if (phase !== "run")
            return
        store.timerLeft = String(TimerMath.left(Number(store.timerEnd), now, minutes))
        store.timerStamp = String(now)
        store.timerState = "pause"
    }
    function resume() {
        if (phase !== "pause")
            return
        now = clock()
        store.timerEnd = String(now + Number(store.timerLeft))
        store.timerState = "run"
    }
    function stop() { store.timerState = "idle" }
    function choose(min) { if (phase === "idle") store.timerMinutes = min }

    function tick() {
        now = clock()
        // More left than its own length: the clock was set back, or the file is damaged. It runs one length from now on.
        if (phase === "run" && Number(store.timerEnd) - now > minutes * 60000 + 60000)
            store.timerEnd = String(now + minutes * 60000)
        if (phase === "run" && now >= Number(store.timerEnd)) {
            var ended = Number(store.timerEnd)
            store.timerStamp = String(ended)
            store.timerState = "done"
            finished(ended, minutes)
        }
    }

    // One look at the moment the shown second changes; out of sight, one when the time is up. The wait is never
    // longer than half a minute: it stands still while the computer sleeps, and the clock can be set.
    Timer {
        id: ticker
        interval: TimerMath.wait(timer.leftMs, timer.shown)
        repeat: true
        running: timer.phase === "run"
        onTriggered: timer.tick()
    }
}
