import QtQuick

// The place in the song on Home: one line with a knob, the time played and the whole length under it. Click or drag
// goes to a place; the player is told once, when the pointer lets go. Escape puts it back. Left and right go 5
// seconds. A player that cannot go to a place has the line without a knob.
Item {
    id: line
    property var shell
    property var song
    property var clock             // microseconds as text
    property real timesY: 39       // where the two times stand
    readonly property var look: shell.look
    readonly property var media: song.media
    readonly property bool can: !!media.canSeek
    property real want: -1         // the place under the pointer or the keys, microseconds; -1: none of them is at it
    readonly property bool held: want >= 0
    readonly property real share: held ? want / media.length : song.share
    function s(v) { return Math.round(v * shell.dpr) / shell.dpr }
    function cut(us) { return Math.max(0, Math.min(media.length, us)) }
    function placeAt(x) { return cut(x / width * media.length) }
    function by(us) { if (can) { want = cut((held ? want : song.at) + us); keyTimer.restart() } }
    function tell() { keyTimer.stop(); var to = want; want = -1; if (to >= 0 && can) media.seek(to) }
    function drop() { keyTimer.stop(); want = -1; pointer.down = false }
    // several strokes in a row are one jump
    Timer { id: keyTimer; interval: 150; onTriggered: line.tell() }
    // another song, or titles are hidden: the place was meant for the one before
    Connections { target: line.song; function onKeyChanged() { line.drop() } }
    onCanChanged: if (!can) drop()

    height: s(56)
    activeFocusOnTab: can
    Accessible.role: can ? Accessible.Slider : Accessible.ProgressBar
    Accessible.name: "Place in the song"
    Accessible.description: clock(song.at) + " of " + clock(media.length)
    Accessible.focusable: can
    Accessible.onIncreaseAction: by(5e6)
    Accessible.onDecreaseAction: by(-5e6)
    Keys.onPressed: (e) => {
        if (e.key === Qt.Key_Escape && held) { drop(); e.accepted = true }
        if (!can || e.key !== Qt.Key_Left && e.key !== Qt.Key_Right) return
        shell.keyboardUsed = true
        by(e.key === Qt.Key_Left ? -5e6 : 5e6)
        e.accepted = true
    }

    readonly property real middle: s(12)
    readonly property real thick: s(can && (pointer.containsMouse || pointer.down) ? 6 : 4)
    readonly property real upper: middle - s(thick / 2)
    // the two parts end at the knob, so nothing shows through it while the page fades
    readonly property real cutL: can ? Math.max(0, knob.x) : s(width * share)
    readonly property real cutR: can ? Math.min(width, knob.x + knob.width) : cutL
    Rect { shell: line.shell; x: line.cutR; y: line.upper; width: parent.width - x; height: line.thick; topRightRadius: height / 2; bottomRightRadius: height / 2; color: line.look.rail }
    Rect { shell: line.shell; y: line.upper; width: line.cutL; height: line.thick; topLeftRadius: Math.min(width, height / 2); bottomLeftRadius: topLeftRadius; color: line.look.accent }
    Rect {
        shell: line.shell
        id: knob
        visible: line.can
        width: line.s(12); height: width; radius: width / 2
        x: line.s(line.width * line.share - width / 2); y: line.middle - line.s(width / 2)
        color: line.look.accent
    }
    Rect {
        shell: line.shell
        x: knob.x - 4; y: knob.y - 4; width: knob.width + 8; height: width; radius: width / 2
        color: "transparent"
        rim: line.activeFocus && line.shell.keyboardUsed ? 2 : 0
        rimColor: line.look.accent
    }
    component Small: Text { textFormat: Text.PlainText; color: line.look.ink2; font.pixelSize: 12; font.features: { "tnum": 1 }; Accessible.ignored: true }
    Small { y: line.s(line.timesY); text: line.clock(line.held ? line.want : line.song.at) }
    Small { x: line.s(line.width - width); y: line.s(line.timesY); text: line.clock(line.media.length) }

    MouseArea {
        id: pointer
        property bool down: false
        width: parent.width; height: line.s(24)
        enabled: line.can
        hoverEnabled: true
        preventStealing: true
        onPressed: (e) => { line.shell.keyboardUsed = false; line.forceActiveFocus(Qt.MouseFocusReason); keyTimer.stop(); down = true; line.want = line.placeAt(e.x) }
        onPositionChanged: (e) => { if (down) line.want = line.placeAt(e.x) }
        onReleased: { if (down) { down = false; line.tell() } }
        onCanceled: line.drop()
    }
    // the time under the pointer, on a plate: a long title may stand behind it
    Rect {
        shell: line.shell
        readonly property real at: line.held ? line.width * line.share : Math.max(0, Math.min(line.width, pointer.mouseX))
        visible: line.can && (pointer.containsMouse || pointer.down)
        width: line.s(there.width + 12); height: line.s(20); radius: 4
        x: line.s(Math.max(-6, Math.min(line.width + 6 - width, at - width / 2))); y: line.s(-16)
        color: line.look.ink
        Text {
            id: there
            x: line.s(6); y: line.s((parent.height - height) / 2)
            textFormat: Text.PlainText
            text: line.clock(line.placeAt(parent.at))
            color: line.look.face
            font.pixelSize: 12
            font.features: { "tnum": 1 }
            Accessible.ignored: true
        }
    }
}
