import QtQuick
import "Icons.js" as Icons

// The Home page: what the top bar gives, for when it is hidden.
//   a song   its picture (which belongs to the frame), title, artist, place, previous, play or pause, next, and the
//            players when there is more than one; at the right a narrow column (HomeSmall.qml)
//   none     the time, the date and the week (HomeClock.qml); at the right the controls (HomeControls.qml)
// While the screen is shared or recorded, or Crest cannot tell because the privacy dots are not running or have no
// reading (media.hidden, media.hiddenWhy), it names nothing: no title, artist, cover, app icon or player name, no
// network or device name. The time takes the title's place, and the song keeps its line and its buttons.
// It comes with the panel: every part rides up from below and shows when the shape has room for it.
Page {
    id: page
    property var frame
    readonly property var media: shell.media
    readonly property var song: frame.song
    readonly property real p: frame.p
    function clock(us) {
        var t = Math.max(0, Math.floor(us / 1000000)), h = Math.floor(t / 3600), m = Math.floor(t / 60) % 60, sec = t % 60
        var mm = h > 0 && m < 10 ? "0" + m : "" + m
        return (h > 0 ? h + ":" : "") + mm + ":" + (sec < 10 ? "0" : "") + sec
    }
    readonly property bool hidden: !!media.hidden
    readonly property bool idle: !media.available
    readonly property bool veiled: media.available && hidden
    readonly property bool music: media.available && !hidden
    readonly property real picture: music ? 1 : 0      // the frame's cover is there only with a song that may be named
    // where the column is now, and how wide it is in the open panel. On its way the wall never cuts a word.
    readonly property real column: frame.from + frame.column
    readonly property real endColumn: look.column(1, width)
    readonly property bool hasSide: width >= 860 && !!shell.countdown
    readonly property real columnWidth: hasSide ? width - 271 - endColumn : width - 44 - endColumn
    readonly property real squeeze: p >= 1 ? 1 : Math.max(0.1, Math.min(1, (frame.wall - frame.column - 28) / columnWidth))
    // without a song: the controls take the right half. A narrow screen has no room for them.
    readonly property bool hasControls: width >= 640 && !!shell.countdown
    readonly property real controlsW: hasControls ? Math.min(448, Math.max(340, width - 464)) : 0
    readonly property real clockRoom: hasControls ? width - controlsW - 72 : width - 48
    // the song's line and buttons while the titles are hidden, below the date
    readonly property real lineW: Math.min(346, clockRoom - 6)
    // as large as the title fits into two lines; `wide` is its width at 36 px
    function titleSize(wide) {
        return [36, 30, 24].filter(function (z) { return z <= 36 * columnWidth / 212 && wide * 1.15 * z / 36 <= columnWidth * (z > 30 ? 1.15 : 2) })[0] || (columnWidth < 200 ? 20 : 24)
    }

    component Words: Text { textFormat: Text.PlainText; horizontalAlignment: Text.AlignLeft; elide: Text.ElideRight; color: page.look.ink }
    component Small: Words { color: page.look.ink2; font.pixelSize: 12; font.features: { "tnum": 1 } }

    // ---- title and artist ----
    Item {
        x: page.s(page.column); y: page.s(-20 * (1 - page.p))
        width: page.columnWidth
        transformOrigin: Item.TopLeft
        scale: page.squeeze
        opacity: page.frame.ramp(page.p, 0.24, 0.70)
        visible: opacity > 0.003

        // of the song now and the one before. The artist's line stands at 87 (its words at 90), the title on it, one of two
        // lines a little higher.
        Repeater {
            model: page.music ? 2 : 0
            Item {
                id: block
                required property int index
                readonly property bool old: index === 0
                readonly property real k: page.song.turn.at
                readonly property bool still: !!page.shell.reduced
                x: still ? 0 : old ? -page.song.dir * 7 * k : page.song.dir * 12 * (1 - k)
                y: Math.max(page.s(8), page.s((title.lineCount > 1 ? 78 : 87) - title.height))
                TextMetrics { id: ruler; text: title.text; font.family: page.look.serif; font.pixelSize: 36 }
                Words {
                    id: title
                    width: page.columnWidth
                    wrapMode: Text.Wrap
                    maximumLineCount: 2
                    lineHeight: lineCount > 1 ? 0.94 : 1
                    text: block.old ? page.song.oldTitle : page.song.title
                    font.family: page.look.serif
                    font.pixelSize: page.titleSize(ruler.advanceWidth)
                    opacity: block.old ? 1 - page.frame.ramp(block.k, 0, 0.35) : page.frame.ramp(block.k, 0.30, 0.80)
                    visible: opacity > 0.003 && text !== ""
                    Accessible.role: Accessible.Heading
                    Accessible.name: text
                    Accessible.ignored: block.old
                }
                Words {
                    y: Math.max(page.s(title.height), page.s(87 - block.y))
                    width: page.columnWidth; height: page.s(24)
                    verticalAlignment: Text.AlignVCenter
                    maximumLineCount: 1
                    clip: true
                    text: block.old ? page.song.oldArtist : page.song.artist
                    color: page.look.ink2
                    font.pixelSize: 15
                    opacity: block.old ? 1 - page.frame.ramp(block.k, 0, 0.35) : page.frame.ramp(block.k, 0.40, 0.90)
                    visible: opacity > 0.003 && text !== ""
                    Accessible.ignored: block.old
                }
            }
        }
    }

    // ---- the time, while no song is named ----
    Loader {
        active: page.idle || page.veiled
        y: page.s(-20 * (1 - page.p))
        opacity: page.frame.ramp(page.p, 0.24, 0.70)
        visible: opacity > 0.003
        sourceComponent: HomeClock { shell: page.shell; room: page.clockRoom; week: page.idle }
    }

    // ---- the place in the song ----
    SeekLine {
        shell: page.shell
        song: page.song
        clock: page.clock
        x: page.s(page.veiled ? 30 : page.column); y: page.s((page.veiled ? 198 : 135) - 36 * (1 - page.p))
        width: page.s(page.veiled ? page.lineW : page.columnWidth * page.squeeze)
        timesY: page.veiled ? 22 : 39
        opacity: page.frame.ramp(page.p, 0.42, 0.80)
        visible: opacity > 0.003 && page.song.known
    }
    Item {     // no length came: not every source has one, and nobody says why
        readonly property var player: page.media.players.filter(function (e) { return e.current })[0]
        x: page.s(page.veiled ? 30 : page.column); y: page.s((page.veiled ? 200 : 139) - 36 * (1 - page.p))
        width: page.veiled ? page.lineW : page.columnWidth
        opacity: page.frame.ramp(page.p, 0.42, 0.80)
        visible: opacity > 0.003 && page.media.available && !(page.media.length > 0)
        Words { id: playerName; width: parent.width; text: parent.player && parent.player.name && !page.hidden && !(page.media.length > 0) ? parent.player.name : ""; font.pixelSize: 13; font.weight: Font.Medium }
        Words { y: page.s(playerName.text ? 20 : 0); width: parent.width; text: playerName.text ? "no set length" : "No set length"; color: page.look.ink2; font.pixelSize: 13 }
    }

    // ---- the buttons ----
    Item {
        x: page.s(page.veiled ? 30 : page.column); y: page.s((page.veiled ? 236 : 209) - 76 * (1 - page.p))
        opacity: page.frame.ramp(page.p, 0.58, 0.90)
        visible: !page.idle && opacity > 0.003
        Button {
            id: back
            shell: page.shell
            x: page.s(page.veiled ? -10 : -8)
            width: page.s(page.veiled ? 36 : 40); height: page.s(48)
            iconSize: page.veiled ? 20 : 24
            path: Icons.skipBack
            label: "Previous track"
            visible: page.media.canPrevious
            onActivated: { page.song.step(-1); page.media.previous() }
        }
        Button {
            id: play
            shell: page.shell
            x: page.s(page.veiled ? 33 : 43)
            width: page.s(page.veiled ? 44 : 56); height: page.s(48)
            iconSize: page.veiled ? 28 : 36
            q: page.shell.playing.at
            label: page.media.playing ? "Pause" : "Play"
            visible: page.media.canToggle
            onActivated: page.media.toggle()
        }
        Button {
            id: forward
            shell: page.shell
            x: page.s(page.veiled ? 84 : 110)
            width: page.s(page.veiled ? 36 : 40); height: page.s(48)
            iconSize: page.veiled ? 20 : 24
            path: Icons.skipForward
            label: "Next track"
            visible: page.media.canNext
            onActivated: { page.song.step(1); page.media.next() }
        }
    }
    Words {
        visible: page.veiled && opacity > 0.003
        opacity: page.frame.ramp(page.p, 0.58, 0.90)
        x: page.s(30 + page.lineW - width); y: page.s(260 - height / 2 - 20 * (1 - page.p))
        width: Math.min(implicitWidth, page.s(page.lineW - 136))
        text: "Titles and names are hidden"
        color: page.look.ink2
        font.pixelSize: 13
    }

    // The controls hang on the right wall, and show when they are clear of the column. They are put together on the
    // way, beside the drawing, because no part of them is seen in the first half.
    property bool under: false
    onPChanged: if (p > 0.3) under = true
    Component.onCompleted: if (p > 0.3) under = true
    Loader {
        id: column3
        active: page.under && (page.music ? page.hasSide : page.hasControls)
        asynchronous: page.p < 1
        sourceComponent: page.music ? narrow : broad
        opacity: page.frame.ramp(page.p, 0.80, 1)
        visible: opacity > 0.003
        x: page.s(page.frame.from + page.frame.wall - 24 - width); y: 0
        width: page.s(page.music ? 204 : page.controlsW); height: page.height
    }
    Component { id: narrow; HomeSmall { shell: page.shell; shown: page.showing } }
    Component { id: broad; HomeControls { shell: page.shell; shown: page.showing } }

    // left of the players, else of "Show top bar" or the gear
    Loader {
        id: liveLoader
        active: page.under
        readonly property real edge: (players.visible ? players.x - 8 : page.stripTo + (page.shell.barButton ? 5 : 0))
        x: page.s(edge - width); y: page.s(297 + page.frame.low)
        opacity: page.frame.rowShown
        sourceComponent: HomeLive { shell: page.shell; most: liveLoader.edge - page.stripFrom }
    }
    // the keyboard starts on play or pause; a player that offers none, on what it does offer. Asked of the
    // player, not of `visible`: the page itself is not shown yet at this moment.
    function focusFirst() {
        if (idle) return !!column3.item && column3.item.focusFirst()
        var first = media.canToggle ? play : media.canNext ? forward : media.canPrevious ? back : null
        if (first) first.forceActiveFocus(Qt.TabFocusReason)
        return !!first
    }

    // At the right end of the strip, before the gear: a switch when there is more than one player.
    Row {
        id: players
        readonly property var list: page.media.players
        readonly property real most: Math.floor((page.stripTo - page.stripFrom - (list.length - 1) * 8) / Math.max(1, list.length))
        visible: list.length > 1 && opacity > 0.01
        x: page.s(page.stripTo - width); y: page.s(297 + page.frame.low)
        opacity: page.frame.rowShown
        spacing: page.s(8)
        Repeater {
            model: players.visible ? players.list.length : 0
            Button {
                required property int index
                readonly property var entry: players.list[index] || ({ name: "", service: "", current: false })
                shell: page.shell
                width: page.s(Math.min(players.most, Math.max(72, Math.ceil(implicitTextWidth) + 32)))
                height: page.s(30)
                // a player's name is its own claim: numbered while titles are hidden
                readonly property string name: page.hidden ? "Player " + (index + 1) : entry.name
                text: name
                label: (page.hidden ? name : "Player " + name) + (entry.current ? ", shown" : "")
                current: entry.current
                onActivated: page.media.select(entry.service)
            }
        }
    }
}
