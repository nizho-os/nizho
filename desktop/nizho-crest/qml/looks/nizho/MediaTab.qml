import QtQuick
import "Icons.js" as Icons

// The face of the tab while something plays: picture, title, play or pause, and the progress line.
// The tab is on every screen, also the ones other people see in a call. While the screen is shared
// or recorded, or Crest cannot tell (media.hidden), it names nothing: the note, "Playing" or
// "Paused", and play or pause. The open panel says why.
Item {
    id: tab
    property var shell
    readonly property var media: shell.media
    readonly property var look: shell.look
    function s(v) { return Math.round(v * shell.dpr) / shell.dpr }
    width: 2 * shell.geo.tabHalfW
    height: shell.geo.tideDepth

    Accessible.role: Accessible.Grouping
    readonly property bool hidden: !!media.hidden
    readonly property string hiddenText: media.playing ? "Playing" : "Paused"
    Accessible.name: hidden ? hiddenText + ". Titles are hidden."
                            : (media.playing ? "Now playing: " : "Paused: ") + media.title

    Image {
        id: art
        x: tab.s(14); y: tab.s(4)
        width: tab.s(22); height: tab.s(22)
        source: tab.hidden ? "" : tab.media.art
        sourceSize: Qt.size(Math.ceil(22 * tab.shell.dpr), Math.ceil(22 * tab.shell.dpr))
        fillMode: Image.PreserveAspectCrop
        cache: false
        asynchronous: true
        readonly property bool there: status === Image.Ready && implicitWidth > 1
        visible: there
    }
    Image {
        id: playerIcon
        x: tab.s(14); y: tab.s(4)
        width: tab.s(22); height: tab.s(22)
        source: art.there || tab.hidden ? "" : tab.media.icon
        sourceSize: Qt.size(Math.ceil(22 * tab.shell.dpr), Math.ceil(22 * tab.shell.dpr))
        cache: false
        readonly property bool there: status === Image.Ready && implicitWidth > 1
        visible: there && !art.there
    }
    Icon {
        visible: !art.there && !playerIcon.there
        x: tab.s(15); y: tab.s(5)
        size: 20
        path: Icons.musicNote
        color: tab.look.ink2
    }
    Text {
        x: tab.s(44); y: tab.s(1)
        // the dots of camera, microphone and screen hang over the middle: the title ends 12 px before them
        width: tab.shell.dots > 0 ? tab.s(tab.width / 2 - (14 * tab.shell.dots - 6) / 2 - 12 - 44) : tab.s(tab.width - 44 - 48)
        height: tab.s(26)
        verticalAlignment: Text.AlignVCenter
        horizontalAlignment: Text.AlignLeft
        textFormat: Text.PlainText
        elide: Text.ElideRight
        maximumLineCount: 1
        clip: true
        text: tab.hidden ? tab.hiddenText : tab.media.title
        color: tab.hidden ? tab.look.ink2 : tab.look.ink
        font.pixelSize: 13
    }
    Button {
        shell: tab.shell
        x: tab.s(tab.width - 14 - 26); y: tab.s(2)
        width: tab.s(26); height: tab.s(24)
        iconSize: 14
        visible: tab.media.canToggle
        path: tab.media.playing ? Icons.pause : Icons.play
        label: tab.media.playing ? "Pause" : "Play"
        onActivated: tab.media.toggle()
    }
    Progress {
        shell: tab.shell
        x: tab.s(14); y: tab.s(28)
        width: tab.s(tab.width - 28)
        shown: tab.visible && !tab.hidden
        visible: known && !tab.hidden
    }
}
