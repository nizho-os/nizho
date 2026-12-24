import QtQuick

// How far the track is. The line moves only while it is on screen and something plays; without a
// length there is no line.
Item {
    id: line
    property var shell
    property bool shown: true
    property bool counts: false   // a time next to the line counts up even when there is no length
    readonly property var media: shell.media
    readonly property bool known: media.length > 0 && media.hasPosition
    property real at: 0     // microseconds
    height: Math.round(2 * shell.dpr) / shell.dpr

    function read() { at = media.position() }
    Connections { target: line.media; function onPositionChanged() { line.read() } }
    Component.onCompleted: read()
    onShownChanged: if (shown) read()
    Timer {
        // one step per pixel of the line, at most four a second
        interval: line.known ? Math.max(250, Math.min(1000, line.media.length / 1000 / Math.max(1, line.width * line.shell.dpr))) : 500
        repeat: true
        running: line.shown && line.media.playing && line.media.hasPosition && (line.known || line.counts)
        onTriggered: line.read()
    }

    visible: known
    Accessible.role: Accessible.ProgressBar
    Accessible.name: "Track position"
    Accessible.description: known ? Math.round(at / media.length * 100) + " %" : ""
    Rectangle { width: parent.width; height: parent.height; color: line.shell.look.track }
    Rectangle {
        width: line.known ? Math.round(line.width * Math.min(1, line.at / line.media.length) * line.shell.dpr) / line.shell.dpr : 0
        height: parent.height
        color: line.shell.look.accent
    }
}
