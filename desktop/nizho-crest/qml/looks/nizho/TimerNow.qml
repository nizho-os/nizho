import QtQuick

// The timer as the panel shows it: whole seconds that are left, one step a second and only while `shown`.
Item {
    id: now
    property var shell
    property bool shown: false
    readonly property var timer: shell.countdown || null
    readonly property bool running: !!timer && timer.running
    readonly property bool paused: !!timer && timer.paused
    readonly property bool idle: !running && !paused
    readonly property int length: timer ? timer.length : 1500
    property int rest: 0           // seconds
    visible: false

    function read() { if (timer) rest = timer.left() }
    Component.onCompleted: read()
    Connections { target: now.timer; function onChanged() { now.read() } }
    Timer {
        // just after each full second of what is left
        interval: 1000
        repeat: true
        running: now.shown && now.running
        triggeredOnStart: true
        onTriggered: { now.read(); interval = now.running ? Math.max(20, (now.timer.end - Date.now()) % 1000 + 15) : 1000 }
    }
    function digits(t) {
        var two = function (n) { return (n < 10 ? "0" : "") + n }, h = Math.floor(t / 3600), m = Math.floor(t / 60) % 60
        return (h > 0 ? h + ":" + two(m) : m) + ":" + two(t % 60)
    }
    function spoken(t) {
        var h = Math.floor(t / 3600), m = Math.floor(t / 60) % 60, s = t % 60
        return [h > 0 ? h + " h" : "", m > 0 ? m + " min" : "", s > 0 ? s + " s" : ""].filter(function (w) { return w !== "" }).join(" ")
    }
}
