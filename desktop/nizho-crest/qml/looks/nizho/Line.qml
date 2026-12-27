import QtQuick

// The line itself. Over windows it carries a rim of the face, so that it reads on any colour; on the top
// bar the bar is the face. While something plays it is longer and the part played takes the accent.
// Titles are hidden (the screen is shared, or Crest cannot tell): no position either, as in the tab.
Item {
    id: line
    property var shell
    readonly property var look: shell.look
    readonly property var media: shell.media
    readonly property var size: look.line
    function s(v) { return Math.round(v * shell.dpr) / shell.dpr }

    readonly property bool music: !!media && media.live
    readonly property bool low: !!shell.low      // the battery: it wins over the place in the song
    readonly property bool known: music && !low && !media.hidden && media.length > 0 && media.hasPosition
    readonly property real w: s(music ? size.musicW : size.w)
    readonly property real h: s(size.h)
    readonly property real rim: height - h             // what the window has below the line
    readonly property real y0: shell.onBar ? rim : 0   // on the bar it ends where the bar ends
    readonly property real x0: s((width - w) / 2)
    readonly property real gap: s(2)
    // whole device pixels: a step that moves nothing draws nothing
    property real at: 0     // microseconds
    readonly property real played: known ? s(w * Math.min(1, at / media.length)) : 0

    function read() { if (known) at = media.position() }
    onKnownChanged: read()
    Connections { target: line.media; function onPositionChanged() { line.read() } }
    Timer {
        // one step for each device pixel of travel, at most one a second
        interval: line.known ? Math.max(1000, line.media.length / 1000 / (line.w * line.shell.dpr)) : 1000
        repeat: true
        running: line.known && line.shell.visible && line.media.playing
        triggeredOnStart: true
        onTriggered: line.read()
    }

    Box {
        dpr: line.shell.dpr
        visible: !line.shell.onBar
        x: line.x0 - line.rim; width: line.w + 2 * line.rim; height: line.height
        bottomLeftRadius: 3; bottomRightRadius: 3
        color: line.look.face
    }
    Box {
        dpr: line.shell.dpr
        x: line.x0; y: line.y0; width: line.w; height: line.h
        topLeftRadius: line.shell.onBar ? 2 : 0; topRightRadius: topLeftRadius
        bottomLeftRadius: line.shell.onBar ? 0 : 2; bottomRightRadius: bottomLeftRadius
        color: line.low ? line.look.warn : line.look.ink2
    }
    Box {
        dpr: line.shell.dpr
        visible: line.played > 0
        x: line.x0; y: line.y0; width: line.played; height: line.h
        topLeftRadius: line.shell.onBar ? 2 : 0; bottomLeftRadius: line.shell.onBar ? 0 : 2
        color: line.look.accent
    }
    Box {
        dpr: line.shell.dpr
        visible: line.played > 0 && line.played < line.w
        x: line.x0 + line.played; y: line.y0; width: Math.min(line.gap, line.w - line.played); height: line.h
        color: line.look.face
    }
}
