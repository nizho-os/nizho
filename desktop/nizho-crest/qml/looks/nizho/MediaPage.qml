import QtQuick
import "Icons.js" as Icons

// The Home page while it holds media only: the picture at the left, then title, artist, position,
// previous, play or pause, next, and the players when there is more than one. Without a picture
// the column takes the width.
// With no player it says so, and that a private Firefox session is not among the apps that report (it
// gets no media player name): "No music playing" would be false for music in that session.
// While the screen is shared or recorded, or Crest cannot tell because the privacy dots are not running or
// have no reading (media.hidden, media.hiddenWhy), it names nothing: no title, artist, cover, app
// icon or player name. It says why in one line, and the controls stay.
Item {
    id: page
    property var shell
    readonly property var media: shell.media
    readonly property var look: shell.look
    function s(v) { return Math.round(v * shell.dpr) / shell.dpr }
    function clock(us) {
        var t = Math.max(0, Math.floor(us / 1000000)), h = Math.floor(t / 3600), m = Math.floor(t / 60) % 60, sec = t % 60
        var mm = h > 0 && m < 10 ? "0" + m : "" + m
        return (h > 0 ? h + ":" : "") + mm + ":" + (sec < 10 ? "0" : "") + sec
    }
    width: 2 * shell.geo.openHalfW
    height: shell.geo.openDepth
    readonly property bool hasArt: art.status === Image.Ready && art.implicitWidth > 1
    readonly property bool hidden: !!media.hidden
    readonly property string why: hidden ? media.hiddenWhy || "shared" : ""
    readonly property string hiddenTitle: why === "shared" ? "Hidden while the screen is shared or recorded" : "Titles are hidden"
    readonly property string hiddenLine: why === "shared" ? "Title and cover come back shortly after."
        : why === "off" ? "Crest can't tell if the screen is shared: Camera and microphone dots aren't running."
        : "Crest can't tell if the screen is shared: the camera and microphone dots have no reading."
    // a line of Crest's own in place of the title and the artist
    readonly property bool note: !media.available || hidden
    // the picture is 404 wide in the full panel and gives way with it on a narrow screen
    readonly property real artWidth: Math.round(width * 404 / 920)
    readonly property real column: artWidth + 33
    readonly property real columnWidth: width - 44 - column
    readonly property int titleSize: Math.max(20, Math.min(36, Math.round(36 * columnWidth / 439)))
    readonly property int noteLines: columnWidth < 400 ? 3 : 2

    // where the picture goes: the cover, or a tile of the same size with the player's own icon
    Rectangle {
        x: 1 / page.shell.dpr; y: 0
        width: page.s(page.artWidth); height: page.s(284)
        visible: !page.hasArt
        color: page.look.hover
        Image {
            id: playerIcon
            x: page.s((parent.width - width) / 2); y: page.s((parent.height - height) / 2)
            width: page.s(128); height: page.s(128)
            source: page.hidden ? "" : page.media.icon
            sourceSize: Qt.size(Math.ceil(128 * page.shell.dpr), Math.ceil(128 * page.shell.dpr))
            cache: false
            visible: status === Image.Ready && implicitWidth > 1
        }
        Icon {
            visible: !playerIcon.visible
            x: page.s((parent.width - size) / 2); y: page.s((parent.height - size) / 2)
            size: 96
            path: Icons.musicNote
            color: page.look.ink2
        }
    }

    Image {
        id: art
        x: 1 / page.shell.dpr; y: 0
        width: page.s(page.artWidth); height: page.s(284)
        source: page.hidden ? "" : page.media.art
        sourceSize: Qt.size(Math.ceil(page.artWidth * page.shell.dpr), Math.ceil(284 * page.shell.dpr))
        fillMode: Image.PreserveAspectCrop
        cache: false
        asynchronous: true
        visible: page.hasArt
        Accessible.role: Accessible.Graphic
        Accessible.name: "Cover picture"
    }

    Item {
        x: page.s(page.column); y: 0
        width: page.s(page.columnWidth); height: parent.height

        // title (two lines at most) and artist sit in the middle of the room above the line; with no
        // player there is no line, and they take the middle of the whole height beside the tile
        readonly property real blockTop: Math.max(page.s(12), page.s(((page.media.available ? 168 : 284) - title.height - (artist.visible ? artist.height + 4 : 0)) / 2))
        Text {
            id: title
            y: parent.blockTop
            width: parent.width
            horizontalAlignment: Text.AlignLeft
            textFormat: Text.PlainText
            wrapMode: Text.Wrap
            elide: Text.ElideRight
            maximumLineCount: 2
            text: !page.media.available ? "No player to show" : page.hidden ? page.hiddenTitle : page.media.title
            color: page.look.ink
            font.family: page.look.serif
            font.pixelSize: page.titleSize
            Accessible.role: Accessible.Heading
            Accessible.name: text
        }
        Text {
            id: artist
            visible: text !== ""
            y: parent.blockTop + title.height + page.s(4)
            // an artist is one line; Crest's own sentences are longer and may take two (three in a narrow panel)
            width: parent.width; height: page.s(page.note ? 22 * page.noteLines : 24)
            verticalAlignment: Text.AlignVCenter
            horizontalAlignment: Text.AlignLeft
            textFormat: Text.PlainText
            wrapMode: page.note ? Text.Wrap : Text.NoWrap
            elide: Text.ElideRight
            maximumLineCount: page.note ? page.noteLines : 1
            clip: true
            text: !page.media.available ? "Music apps that report to the desktop show up here. A private Firefox session does not."
                : page.hidden ? page.hiddenLine : page.media.artist
            color: page.look.ink2
            font.pixelSize: 15
        }

        Progress {
            id: progress
            shell: page.shell
            y: page.s(176)
            width: parent.width
            height: page.s(4)
            shown: page.visible && page.shell.wantOpen
            visible: known && page.media.available
            counts: true
        }
        // without a length the place alone is shown, where the line would be
        Text {
            visible: page.media.available && page.media.hasPosition
            y: page.s(progress.known ? 190 : 176)
            textFormat: Text.PlainText
            text: page.clock(progress.at)
            color: page.look.ink2
            font.pixelSize: 12
            font.features: { "tnum": 1 }
        }
        Text {
            visible: progress.visible
            y: page.s(190)
            width: parent.width
            horizontalAlignment: Text.AlignRight
            textFormat: Text.PlainText
            text: page.clock(page.media.length)
            color: page.look.ink2
            font.pixelSize: 12
            font.features: { "tnum": 1 }
        }

        Button {
            id: back
            shell: page.shell
            x: page.s(-8); y: page.s(218)
            width: page.s(40); height: page.s(48)
            iconSize: 24
            path: Icons.skipBack
            label: "Previous track"
            visible: page.media.canPrevious
            onActivated: page.media.previous()
        }
        Button {
            id: play
            shell: page.shell
            x: page.s(44); y: page.s(218)
            width: page.s(56); height: page.s(48)
            iconSize: 34
            path: page.media.playing ? Icons.pause : Icons.play
            label: page.media.playing ? "Pause" : "Play"
            visible: page.media.canToggle
            onActivated: page.media.toggle()
        }
        Button {
            id: forward
            shell: page.shell
            x: page.s(112); y: page.s(218)
            width: page.s(40); height: page.s(48)
            iconSize: 24
            path: Icons.skipForward
            label: "Next track"
            visible: page.media.canNext
            onActivated: page.media.next()
        }

        // the keyboard starts on play or pause; a player that offers none, on what it does offer
        Connections {
            target: page.shell
            function onFocusFirst() {
                // asked of the player, not of `visible`: the page itself is not shown yet at this moment
                var first = page.media.canToggle ? play : page.media.canNext ? forward : page.media.canPrevious ? back : null
                if (first) first.forceActiveFocus(Qt.TabFocusReason)
            }
        }
    }

    // The strip below holds the Home tab at the left and the player at the right: its name, or a
    // switch when there is more than one.
    Text {
        readonly property var list: page.media.players
        visible: list.length === 1 && !page.hidden
        x: page.s(page.column); y: page.s(300)
        width: page.s(page.columnWidth); height: page.s(30)
        horizontalAlignment: Text.AlignRight
        verticalAlignment: Text.AlignVCenter
        textFormat: Text.PlainText
        elide: Text.ElideRight
        text: list.length === 1 && !page.hidden ? list[0].name : ""
        color: page.look.ink2
        font.pixelSize: 13
    }
    Row {
        id: players
        readonly property var list: page.media.players
        readonly property real most: Math.floor((page.width - 44 - 120 - (list.length - 1) * 8) / Math.max(1, list.length))
        visible: list.length > 1
        x: page.s(page.width - 44 - width); y: page.s(300)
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
