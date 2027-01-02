import QtQuick
import "Icons.js" as Icons

// The timer: what is left as large digits and on a scale of minutes that runs through the panel. The scale is
// also how another length is set, by dragging it. The time itself is kept by countdown.cpp.
Page {
    id: page
    readonly property var timer: shell.countdown
    TimerNow { id: now; shell: page.shell; shown: page.showing }
    readonly property bool running: now.running
    readonly property bool paused: now.paused
    readonly property bool idle: now.idle
    readonly property int most: 180
    property int chosen: Math.max(1, Math.round(now.length / 60))    // minutes, while nothing is set
    readonly property int shown: idle ? chosen * 60 : now.rest       // seconds
    function start(minutes) { main.forceActiveFocus(Qt.OtherFocusReason); chosen = minutes; timer.start(minutes * 60) }
    function choose(minutes) { if (idle) chosen = Math.max(1, Math.min(most, Math.round(minutes))) }
    function focusFirst() { main.forceActiveFocus(Qt.TabFocusReason); return true }

    Text {
        id: number
        readonly property real room: presets.x - 24 - 24
        // one size for every time of the same length: the digits do not change it from second to second
        readonly property int size: Math.min(88, Math.floor(88 * room / ruler.implicitWidth))
        x: page.s(24); y: page.s(10 + (88 - size) * 0.6)
        textFormat: Text.PlainText
        text: now.digits(page.shown)
        color: page.running ? page.look.ink : page.look.ink2
        font.family: page.look.serif
        font.pixelSize: size
        font.letterSpacing: -2 * size / 88
        font.features: { "tnum": 1 }
        Accessible.role: Accessible.StaticText
        Accessible.name: page.idle ? "Timer, " + now.spoken(page.shown) : now.spoken(page.shown) + " left" + (page.paused ? ", paused" : "")
        Text { id: ruler; visible: false; text: number.text.replace(/[0-9]/g, "0"); font.family: page.look.serif; font.pixelSize: 88; font.letterSpacing: -2 }
    }
    // beside the digits what is with them; on a narrow screen, where there is no room, below them
    readonly property bool failed: !!timer && timer.failed
    readonly property real beside: number.x + number.implicitWidth + 20
    Text {
        visible: page.paused && page.beside + implicitWidth <= presets.x - 12
        x: page.s(page.beside); y: page.s(88)
        textFormat: Text.PlainText
        text: "Paused"
        color: page.look.ink2
        font.pixelSize: 15
        Accessible.ignored: true
    }
    Icon { shell: page.shell; visible: page.failed; x: failure.x - page.s(26); y: failure.y + page.s(failure.wide ? 1 : -1); size: failure.wide ? 20 : 18; path: Icons.warning; color: page.look.warn }
    Text {
        id: failure
        readonly property bool wide: presets.x - 24 - page.beside - 26 >= 180
        visible: page.failed
        x: page.s((wide ? page.beside : 24) + 26); y: page.s(wide ? 63 : 118)
        width: page.s((wide ? presets.x : page.width) - 24 - x)
        textFormat: Text.PlainText
        horizontalAlignment: Text.AlignLeft
        wrapMode: Text.Wrap
        lineHeightMode: Text.FixedHeight; lineHeight: page.s(wide ? 22 : 18)
        text: "The timer could not be set." + (wide ? "\n" : " ") + "Press play to try again."
        color: page.look.warn
        font.pixelSize: wide ? 15 : 13
    }

    Row {
        id: presets
        readonly property bool tight: page.width < 800
        x: page.s(page.width - 24 - width); y: page.s(42)
        spacing: page.s(tight ? 6 : 10)
        Repeater {
            model: [5, 15, 25, 50]
            Button {
                required property int modelData
                shell: page.shell
                width: page.s(presets.tight ? 40 : 52); height: page.s(48)
                radius: 14; fontSize: 17; weight: Font.Medium
                text: modelData
                // one click must not throw away a timer that runs: the lengths rest until it is stopped
                enabled: page.idle
                current: mine && !page.idle
                label: modelData + " minutes" + (current ? ", set" : page.idle ? ", start" : "")
                readonly property bool mine: !!page.timer && (page.idle ? page.chosen * 60 : page.timer.length) === modelData * 60
                // waiting: none looks chosen, except the one that could not be set
                fill: page.idle && !page.failed || mine ? page.look.track : page.look.blend(0.045)
                inkColor: page.idle ? page.look.ink : page.look.blend(0.3)
                onActivated: page.start(modelData)
            }
        }
        Item { width: page.s(presets.tight ? 2 : 8); height: 1 }
        Button {
            id: main
            shell: page.shell
            width: page.s(48); height: page.s(48); radius: 24
            current: true
            iconSize: 23
            path: page.running ? Icons.pause : Icons.play
            iconColor: page.look.face
            label: page.running ? "Pause" : page.paused ? "Go on" : "Start, " + page.chosen + " minutes"
            onActivated: page.running ? page.timer.pause() : page.paused ? page.timer.resume() : page.start(page.chosen)
        }
        Button {
            shell: page.shell
            width: page.s(48); height: page.s(48); radius: 24
            visible: !page.idle
            fill: page.look.track
            iconSize: 23
            path: Icons.stop
            label: "Stop"
            onActivated: { page.timer.stop(); main.forceActiveFocus(Qt.OtherFocusReason) }
        }
    }

    // near the end the scale begins inside the panel; in the free place at its left stands when the time is over
    Item {
        visible: page.running && tape.middle - tape.at * tape.minute >= over.width + 24 + 34 + 24
        x: page.s(24); y: page.s(163)
        Icon { shell: page.shell; y: page.s(8); size: 22; path: Icons.timerLine; color: page.look.ink2 }
        Text { x: page.s(36); textFormat: Text.PlainText; text: "Over at"; color: page.look.ink2; font.pixelSize: 13 }
        Text {
            id: over
            x: page.s(36); y: page.s(15)
            textFormat: Text.PlainText
            text: page.running ? new Date(page.timer.end).toLocaleTimeString(Qt.locale(), Locale.ShortFormat) : ""
            color: page.look.ink
            font.family: page.look.serif
            font.pixelSize: 22
            font.features: { "tnum": 1 }
        }
    }

    // ---- the scale: 30 px a minute, a line every 12 s; what is left lies at the left of the hand ----
    Item {
        id: tape
        readonly property real minute: 30
        readonly property real at: page.shown / 60
        readonly property real middle: page.s(page.width / 2)
        readonly property int first: Math.ceil((at - middle / minute) * 5 - 0.01)
        y: page.s(164); width: page.width; height: page.s(100)
        clip: true
        activeFocusOnTab: page.idle
        Accessible.role: Accessible.Slider
        Accessible.name: "Length, " + page.chosen + " minutes"
        Accessible.focusable: page.idle
        Accessible.onIncreaseAction: page.choose(page.chosen + 1)
        Accessible.onDecreaseAction: page.choose(page.chosen - 1)
        Keys.onPressed: (e) => {
            var by = ({ [Qt.Key_Right]: 1, [Qt.Key_Up]: 1, [Qt.Key_Left]: -1, [Qt.Key_Down]: -1, [Qt.Key_PageUp]: 5, [Qt.Key_PageDown]: -5 })[e.key]
            if (by === undefined || !page.idle) return
            page.shell.keyboardUsed = true
            page.choose(page.chosen + by)
            e.accepted = true
        }
        Repeater {
            model: Math.ceil(page.width / 6) + 1
            Rect {
                shell: page.shell
                required property int index
                readonly property int n: tape.first + index
                readonly property bool five: n % 25 === 0
                visible: n >= 0 && n <= page.most * 5
                width: five ? page.s(2) : Math.floor(1.5 * page.shell.dpr) / page.shell.dpr
                height: page.s(five ? 66 : n % 5 === 0 ? 41 : 22)
                x: page.s(tape.middle + (n / 5 - tape.at) * tape.minute) - page.s(width / 2)
                color: n / 5 > tape.at || page.idle ? (five ? page.look.rail : page.look.blend(0.2)) : page.running ? page.look.accent : page.look.ink2
            }
        }
        Repeater {
            model: Math.ceil(page.width / 150) + 2
            Text {
                required property int index
                readonly property int m: (Math.floor(tape.first / 25) + index) * 5
                visible: m >= 0 && m <= page.most && x >= 8 && x + implicitWidth <= tape.width - 8      // none at the very edge or cut in two by it
                x: page.s(tape.middle + (m - tape.at) * tape.minute - implicitWidth / 2); y: page.s(76)
                textFormat: Text.PlainText
                text: m
                color: page.look.ink2
                font.pixelSize: 15
                Accessible.ignored: true
            }
        }
        MouseArea {
            property real from: 0
            property int was: 0
            property bool dragged: false
            anchors.fill: parent
            enabled: page.idle
            preventStealing: true
            cursorShape: !enabled ? Qt.ArrowCursor : pressed ? Qt.ClosedHandCursor : Qt.OpenHandCursor
            onPressed: (e) => { page.shell.keyboardUsed = false; from = e.x; was = page.chosen; dragged = false; tape.forceActiveFocus(Qt.MouseFocusReason) }
            onPositionChanged: (e) => { if (Math.abs(e.x - from) > 4) dragged = true; if (dragged) page.choose(was - (e.x - from) / tape.minute) }
            onReleased: (e) => { if (!dragged) page.choose(tape.at + (e.x - tape.middle) / tape.minute) }
            onWheel: (e) => page.choose(page.chosen + (e.angleDelta.y > 0 ? 1 : -1))
        }
    }
    Rect { shell: page.shell; x: tape.middle - page.s(1); y: page.s(148); width: page.s(2); height: page.s(88); color: page.look.ink }
    Rect {
        shell: page.shell
        readonly property bool ring: tape.activeFocus && page.shell.keyboardUsed
        x: tape.middle - page.s(width / 2); y: page.s(146 - height / 2); width: page.s(ring ? 18 : 12); height: width; radius: width / 2
        color: page.look.ink
        rim: ring ? 3 : 0
        rimColor: page.look.accent
    }
}
