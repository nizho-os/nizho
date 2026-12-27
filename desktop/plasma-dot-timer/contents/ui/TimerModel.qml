// The focus timer's state and clock. `state` here is the plain object of text.js; the rules live there. `now` is the
// clock: it is read again every second while the timer runs (and after a sleep, because the end is an absolute time),
// and a test sets it by hand with `live: false`.
import QtQuick
import "text.js" as Rules

QtObject {
    id: model

    property bool live: true
    // False while nobody can see the tile: then it wakes every 30 s and at the end, not every second.
    property bool shown: true
    property double now: Date.now()
    property var current: Rules.fresh(25)

    readonly property string mode: current.mode
    readonly property int lengthMin: current.lengthMin
    readonly property double left: Rules.remaining(current, now)
    readonly property bool running: current.mode === "running"

    // Sent once when a running timer reaches its end (not again after a restart that finds it already done).
    signal finished()
    // The state changed in a way that should be saved.
    signal changed()

    property Timer ticker: Timer {
        interval: model.shown ? 1000 : Math.max(250, Math.min(30000, model.left + 20))
        repeat: true
        running: model.live && model.current.mode === "running"
        onTriggered: model.tick()
    }

    function load(saved) {
        if (live)
            now = Date.now()
        current = Rules.restore(saved, now)
        afterChange(false)
    }

    function tick() {
        if (live)
            now = Date.now()
        var next = Rules.tick(current, now)
        if (next !== current) {
            current = next
            afterChange(true)
        }
    }

    function afterChange(save) {
        if (current.mode === "done" && !current.notified) {
            current = Rules.marked(current)
            save = true
            finished()
        }
        if (save)
            changed()
    }

    function press() {
        if (live)
            now = Date.now()
        current = Rules.press(current, now)
        afterChange(true)
    }
    function step(direction, count) {
        if (!Rules.canSet(current))
            return
        var length = Rules.stepLength(current.lengthMin, direction, count)
        if (length !== current.lengthMin) {
            current = Rules.fresh(length)
            changed()
        }
    }
    function reset() {
        if (Rules.canReset(current)) {
            current = Rules.reset(current)
            changed()
        }
    }
}
