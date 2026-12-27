import QtQuick
import QtQuick.Shapes

// The words on the tab while something plays, and at its right play or pause, or the timer while one is set. The cover and the line of the song belong to
// the frame: they go on into the panel.
// The tab is on every screen, also the ones other people see in a call. While the screen is shared
// or recorded, or Crest cannot tell (media.hidden), it names nothing: the note, "Playing" or
// "Paused", and play or pause. The open panel says why.
Item {
    id: tab
    property var shell
    property var frame
    readonly property var media: shell.media
    readonly property var look: shell.look
    readonly property var song: frame.song
    function s(v) { return Math.round(v * shell.dpr) / shell.dpr }
    width: frame.wall
    height: shell.geo.tideDepth

    Accessible.role: Accessible.Grouping
    readonly property bool hidden: !!media.hidden
    readonly property string hiddenText: media.playing ? "Playing" : "Paused"
    Accessible.name: hidden ? hiddenText + ". Titles are hidden."
                            : (media.playing ? "Now playing: " : "Paused: ") + media.title
    Accessible.description: now.idle ? "" : now.paused ? "Timer paused" : "Timer running"
    TimerNow { id: now; shell: tab.shell; shown: !!tab.shell.mapped && !tab.shell.resting && tab.frame.p < 0.3 }

    // the dots of camera, microphone and screen hang over the middle: the title ends 12 px before them
    readonly property real room: Math.min(shell.dots > 0 ? (2 * shell.geo.tabHalfW - (14 * shell.dots - 6)) / 2 - 12 - 44 : 208,
                                          now.idle ? 208 : 2 * shell.geo.tabHalfW - clock.back - 12 - 44)
    Text {
        visible: tab.hidden
        x: tab.s(tab.frame.column); y: tab.s(5)
        width: words.width; height: words.height
        verticalAlignment: Text.AlignVCenter
        textFormat: Text.PlainText
        elide: Text.ElideRight
        text: tab.hidden ? tab.hiddenText : ""
        color: tab.look.ink
        font.pixelSize: 13
    }
    TwoSongs {
        id: words
        visible: !tab.hidden
        x: tab.s(tab.frame.column); y: tab.s(5)
        width: tab.s(Math.max(0, Math.min(tab.room, tab.width - 92))); height: tab.s(20)
        song: tab.song
        look: tab.look
        still: !!tab.shell.reduced
        now: tab.hidden ? "" : tab.song.title
        before: tab.hidden ? "" : tab.song.oldTitle
    }
    Button {
        shell: tab.shell
        x: tab.s(tab.width - 21 - 13); y: tab.s(4)
        width: tab.s(26); height: tab.s(24)
        iconSize: 14
        q: tab.shell.playing.at
        visible: now.idle && tab.media.canToggle && tab.frame.p < 0.3
        label: tab.media.playing ? "Pause" : "Play"
        onActivated: tab.media.toggle()
    }
    // What is left of the timer. Pause and stop are on Home.
    Item {
        id: clock
        visible: !now.idle
        readonly property real back: 13 + Math.ceil(ruler.advanceWidth) + 8 + 18     // from the right wall to its left end
        readonly property color ink: now.paused ? tab.look.ink2 : tab.look.ink
        x: tab.s(tab.width - back); y: tab.s(7)
        width: tab.s(18); height: width
        TextMetrics { id: ruler; text: now.digits(now.rest).replace(/[0-9]/g, "0"); font.pixelSize: 13 }
        component Ring: Shape {
            id: ring
            property color color
            property real part: 1
            anchors.fill: parent
            preferredRendererType: Shape.CurveRenderer
            ShapePath {
                strokeWidth: 2; strokeColor: ring.color; fillColor: "transparent"; capStyle: ShapePath.FlatCap
                PathAngleArc { centerX: ring.width / 2; centerY: centerX; radiusX: centerX - 1; radiusY: radiusX; startAngle: -90; sweepAngle: 360 * ring.part }
            }
        }
        Ring { color: tab.look.track }
        Ring { color: clock.ink; part: now.length > 0 ? Math.max(0, Math.min(1, now.rest / now.length)) : 0 }
        Repeater {      // paused
            model: now.paused ? 2 : 0
            Rectangle { required property int index; x: tab.s(6 + 4 * index); y: tab.s(6); width: tab.s(2); height: tab.s(6); color: clock.ink }
        }
        Text {
            x: tab.s(26); y: tab.s(8 - height / 2)
            textFormat: Text.PlainText
            text: now.digits(now.rest)
            color: tab.look.ink2
            font.pixelSize: 13
            font.features: { "tnum": 1 }
            Accessible.ignored: true
        }
    }
}
