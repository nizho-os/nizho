pragma Singleton
import QtQuick

// Calls are kept here and go to `answer(message, reply)`, which a test sets. Without it nobody answers.
QtObject {
    id: bus
    property var calls: []
    property var answer: null
    property Component replyMaker: Component {
        QtObject {
            property bool isError: false
            property var error: ({ name: "", message: "" })
            property var value
            signal finished()
            // As the real module: a text or a number comes wrapped.
            function done(v) { value = v; finished() }
            function fail(name) { isError = true; error = { name: name, message: "" }; finished() }
        }
    }
    function asyncCall(message) {
        calls.push(message)
        var reply = replyMaker.createObject(bus)
        // Like the real one, never before the caller has gone on.
        waiting.push([message, reply])
        next.start()
        return reply
    }
    property var waiting: []
    property Timer next: Timer {
        interval: 0
        onTriggered: { var now = bus.waiting; bus.waiting = []; now.forEach(function (w) { if (bus.answer) bus.answer(w[0], w[1]) }) }
    }
}
