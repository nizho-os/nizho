// What the tab and the panel show of the song: the words now and those before, the way between them
// (`turn`), the cover's own way (`cross`), and the place in the song. No look in here.
//
// A new song starts to show when its cover is there, at most `waitMs` after its title is known. Then the old
// words go and the new ones come, both hanging on `turn`. A third song in the meantime ends that quickly and
// comes next; there is never a queue. While titles are hidden nothing is kept, neither words nor pictures.
import QtQuick
import "Motion.js" as Motion

QtObject {
    id: song
    property var media: null
    property var cover: null      // cover.h; the tests use a stand-in
    property bool seen: false     // the tab or the panel is on the screen
    property bool plain: false    // reduced motion
    property real plainMs: 150
    property real frameS: 1 / 60
    property real slow: 1
    property real seconds: 0.4
    property real hurryS: 0.15
    property int waitMs: 300

    readonly property bool hidden: !media || !!media.hidden
    property string title
    property string artist
    property string oldTitle
    property string oldArtist
    property int dir: 1           // the new one comes from this side: 1 right (next), -1 left (previous)
    property Spring turn: Spring { to: 1; seconds: song.seconds; seen: song.seen; plain: song.plain; plainMs: song.plainMs; frameS: song.frameS; slow: song.slow; onAtChanged: if (at === to) song.turned() }
    property Spring cross: Spring { to: 1; seconds: song.seconds; seen: song.seen; plain: song.plain; plainMs: song.plainMs; frameS: song.frameS; slow: song.slow }

    property bool due: false      // a title that is not shown yet
    property string shownArt
    property real oldShare: 0
    property bool begun: false    // the first song after the tab or the panel came: its cover is a moment late

    // previous or next was pressed: the next change comes from that side
    function step(d) { dir = d; sideTimer.restart() }
    property Timer sideTimer: Timer { interval: 3000; onTriggered: song.dir = 1 }

    function forget() {
        waitTimer.stop()
        due = false
        title = artist = oldTitle = oldArtist = shownArt = ""
        turn.land(); cross.land()
        if (cover) cover.clear()
    }
    function look() {
        if (!seen || !cover) return
        if (hidden || !media.available) { if (title !== "" || shownArt !== "" || cover.next !== "") forget(); return }
        cover.next = media.art
        if (media.title !== title) {
            due = true
            if (title === "" || cover.ready) change()
            else if (!waitTimer.running) waitTimer.restart()
        } else {
            due = false
            waitTimer.stop()
            if (media.artist !== artist) artist = media.artist
            picture()
        }
    }
    function change() {
        if (!due) return
        if (turn.at !== turn.to) { turn.seconds = hurryS; return }   // turned() comes back here
        waitTimer.stop()
        due = false
        var fresh = title === ""
        oldTitle = title; oldArtist = artist; oldShare = share
        title = media.title; artist = media.artist
        turn.seconds = seconds
        if (!fresh) turn.start(0)
        // the old picture never stays under a new title: without the new one the tile takes its place
        cover.show()
        shownArt = cover.ready ? cover.next : ""
        if (fresh) { cross.land(); begun = true; beginTimer.restart() } else cross.start(0)
        read()
    }
    function turned() { if (due && (cover.ready || !waitTimer.running)) change() }
    function picture() {
        if (due || !cover || !cover.ready || cover.next === shownArt) return
        cover.show()
        shownArt = cover.next
        if (begun) cross.land(); else cross.start(0)   // the tab has only begun to come: no change to be seen
    }
    property Timer beginTimer: Timer { interval: song.waitMs; onTriggered: song.begun = false }
    property Timer waitTimer: Timer { interval: song.waitMs; onTriggered: song.change() }

    onSeenChanged: if (seen) look(); else forget()
    onHiddenChanged: if (hidden) forget(); else look()
    onCoverChanged: look()
    // the service tells all its values at once; one look at the end of that is enough
    readonly property string key: media ? [media.available, media.title, media.artist, media.art].join("\n") : ""
    onKeyChanged: Qt.callLater(look)
    property Connections arrives: Connections {
        target: song.cover
        function onReadyChanged() { if (song.cover.ready) { if (song.due) song.change(); else song.picture() } }
    }

    // ---- the place in the song ----
    property real lineDevicePx: 1    // how long the line is drawn
    property bool counts: false      // a time next to the line counts up even when there is no length
    readonly property bool known: !!media && media.available && media.length > 0 && media.hasPosition
    property real at: 0              // microseconds
    readonly property real played: known ? Math.max(0, Math.min(1, at / media.length)) : 0
    // at the next song the line runs back to its start
    readonly property real share: turn.place < 1 ? oldShare * (1 - Motion.ramp(turn.at, 0, 0.8)) : played
    function read() { at = media ? media.position() : 0 }
    property Connections places: Connections { target: song.media; ignoreUnknownSignals: true; function onPositionChanged() { song.read() } }
    property Timer clock: Timer {
        // one step for each pixel of the line, at most four a second
        interval: song.known ? Math.max(250, Math.min(1000, song.media.length / 1000 / Math.max(1, song.lineDevicePx))) : 500
        repeat: true
        running: song.seen && !!song.media && song.media.playing && song.media.hasPosition && (song.counts || song.known && !song.hidden)
        triggeredOnStart: true
        onTriggered: song.read()
    }
}
