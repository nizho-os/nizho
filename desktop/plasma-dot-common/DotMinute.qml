// The time of day to the minute, from one single-shot timer aimed at the next minute boundary: no per-second
// tick. After each shot it reads the clock again and aims at the following boundary, so a late wake-up (suspend,
// a busy system) corrects itself. `source` is a function returning a Date; tests replace it.
import QtQuick

Item {
    id: minute

    property var source: function () { return new Date() }
    property int hours: 0
    property int minutes: 0
    // The instant that was read, in ms since the epoch: one value to derive every zone's time from.
    property real instant: 0
    // Milliseconds from `ms` (a time in ms since the epoch) to the next minute boundary, plus a 5 ms margin so the
    // timer never wakes just before it.
    function untilNext(ms) { return 60000 - (ms % 60000) + 5 }

    function read() {
        var now = minute.source()
        minute.instant = now.getTime()
        minute.hours = now.getHours()
        minute.minutes = now.getMinutes()
        shot.interval = untilNext(now.getTime())
        shot.restart()
    }

    Timer {
        id: shot
        repeat: false
        onTriggered: minute.read()
    }
    Component.onCompleted: read()
}
