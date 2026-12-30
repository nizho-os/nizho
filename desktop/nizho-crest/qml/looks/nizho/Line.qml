import QtQuick

// The line itself. Below it and at its ends it carries a rim of the face, so that it reads on any colour: over
// windows, and on the top bar's lower edge, where the window below can be as light as the line. While
// something plays it is longer and the part played takes the accent.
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
    readonly property real rim: s(size.boxH) - h
    readonly property real y0: shell.onBar ? s(size.boxH) - h : 0   // on the bar it ends where the bar ends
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
        running: line.known && line.shell.shown && line.media.playing
        triggeredOnStart: true
        onTriggered: line.read()
    }

    Box {
        dpr: line.shell.dpr
        x: line.x0 - line.rim; y: line.y0; width: line.w + 2 * line.rim; height: line.h + line.rim
        bottomLeftRadius: 3; bottomRightRadius: 3
        color: line.look.face
    }
    Box {
        dpr: line.shell.dpr
        x: line.x0; y: line.y0; width: line.w; height: line.h
        topLeftRadius: line.shell.onBar ? 2 : 0; topRightRadius: topLeftRadius
        bottomLeftRadius: 2; bottomRightRadius: 2
        color: line.low ? line.look.warn : line.look.ink2
    }
    Box {
        dpr: line.shell.dpr
        visible: line.played > 0
        x: line.x0; y: line.y0; width: line.played; height: line.h
        topLeftRadius: line.shell.onBar ? 2 : 0; bottomLeftRadius: 2
        color: line.look.accent
    }
    Box {
        dpr: line.shell.dpr
        visible: line.played > 0 && line.played < line.w
        x: line.x0 + line.played; y: line.y0; width: Math.min(line.gap, line.w - line.played); height: line.h
        color: line.look.face
    }
}
