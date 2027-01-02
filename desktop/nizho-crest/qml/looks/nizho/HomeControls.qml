import QtQuick
import "Icons.js" as Icons

// The right of Home while no song is shown: the two radios, sound, brightness, and a row with battery, timer and
// notifications. What this computer has no part for is left out, and the rest takes its room.
Item {
    id: side
    property var shell
    property bool shown: false
    HomeInfo { id: info; shell: side.shell; shown: side.shown }
    readonly property var look: shell.look
    function s(v) { return Math.round(v * shell.dpr) / shell.dpr }
    function open(page) { shell.showPage(look.pages.findIndex(function (p) { return p.id === page })) }
    function settings(what) { shell.host.open(what); shell.closePanel() }
    function focusFirst() {
        var first = [netRound, netArrow, btRound, sound, light, dial].filter(function (c) { return c.visible })[0]
        if (first) first.forceActiveFocus(Qt.TabFocusReason)
        return !!first
    }
    height: s(284)
    readonly property bool hasSound: info.sys.hasSound
    readonly property bool hasLight: light.there
    readonly property real netY: hasSound || hasLight ? 28 : 72
    readonly property real tileW: info.hasNet && info.hasBt ? s((width - 40) / 2) : width

    component Words: Text { textFormat: Text.PlainText; color: side.look.ink; font.pixelSize: 13; font.weight: Font.Medium; elide: Text.ElideRight; Accessible.ignored: true }
    component Small: Text { textFormat: Text.PlainText; color: side.look.ink2; font.pixelSize: 12; font.features: { "tnum": 1 }; elide: Text.ElideRight; Accessible.ignored: true }
    component Big: Text { textFormat: Text.PlainText; color: side.look.ink; font.family: side.look.serif; font.pixelSize: 20; font.features: { "lnum": 1, "tnum": 1 }; elide: Text.ElideRight; Accessible.ignored: true }
    component Way: Button { shell: side.shell; fill: side.look.face }
    component Caret: Icon { shell: side.shell; size: 16; path: Icons.caretRight; color: side.look.ink2 }

    // ---- the radios ----
    Item {
        visible: info.hasNet
        y: side.s(side.netY); width: side.tileW; height: side.s(48)
        HomeRound {
            id: netRound
            shell: side.shell
            visible: info.netSwitch
            width: side.s(48); height: width
            on: info.netOn
            path: info.netPath
            label: info.netName + (on ? ", on" : ", off")
            onActivated: info.switchNet()
        }
        // nothing to switch here (a cable, or a switch on the computer itself): a mark, not a button
        Rect {
            shell: side.shell
            visible: !info.netSwitch
            width: side.s(48); height: width; radius: width / 2
            color: side.look.track
            Icon { shell: side.shell; x: side.s(13); y: side.s(13); size: 22; path: info.netPath; color: side.look.ink }
        }
        Way {
            id: netArrow
            x: side.s(52); width: side.s(parent.width - 44); height: parent.height
            label: info.netName + " in Settings, " + info.netNote
            onActivated: side.settings("Wi-Fi")
        }
        Words { x: side.s(60); y: side.s(14 - height / 2); width: side.s(parent.width - 84); text: info.netName }
        Small { x: side.s(60); y: side.s(34 - height / 2); width: side.s(parent.width - 84); text: info.netNote }
        Caret { x: side.s(parent.width - size); y: side.s(16) }
    }
    Item {
        visible: info.hasBt
        x: info.hasNet ? side.s(side.width - side.tileW) : 0; y: side.s(side.netY); width: side.tileW; height: side.s(48)
        HomeRound {
            id: btRound
            shell: side.shell
            width: side.s(48); height: width
            on: info.btOn
            path: Icons.bluetoothBold
            label: "Bluetooth" + (on ? ", on" : ", off")
            onActivated: info.switchBt()
        }
        Way {
            x: side.s(52); width: side.s(parent.width - 44); height: parent.height
            label: "Bluetooth in Settings, " + info.btNote
            onActivated: side.settings("Bluetooth")
        }
        Words { x: side.s(60); y: side.s(14 - height / 2); width: side.s(parent.width - 84); text: "Bluetooth" }
        Small { x: side.s(60); y: side.s(34 - height / 2); width: side.s(parent.width - 84); text: info.btNote }
        Caret { x: side.s(parent.width - size); y: side.s(16) }
    }

    // ---- sound and brightness ----
    VolumeBar {
        id: sound
        shell: side.shell
        sys: info.sys
        y: side.s(side.hasLight ? 100 : 128); width: side.width; height: side.s(48)
    }
    BrightnessBar {
        id: light
        shell: side.shell
        screen: info.sys.screen
        y: side.s(side.hasSound ? 156 : 128); width: side.width; height: side.s(48)
    }
    Rect { shell: side.shell; y: side.s(220); width: side.width; height: 1 / side.shell.dpr; color: side.look.hair }

    // ---- battery, timer, notifications, and the copied item when that is switched on ----
    readonly property bool hasBattery: info.sys.hasBattery
    // Three things have room beside each other. With the copied item, and on a narrow screen, battery and notifications
    // are small lines over each other in the first place, as beside a song.
    readonly property bool stacked: hasBattery && (!!info.clip || info.hasNotes && width < 440)
    readonly property bool bell: info.hasNotes && !stacked
    readonly property int count: 1 + (hasBattery ? 1 : 0) + (bell ? 1 : 0) + (info.clip ? 1 : 0)
    readonly property bool three: count > 2
    readonly property real slotW: count === 1 ? width : s(width * (three ? 162 : 244) / 448)
    function slotX(n) { return s(width * (three ? 162 : 244) * n / 448) }
    readonly property real bellX: slotX(hasBattery ? 2 : 1)
    readonly property real clipX: stacked ? timerX + (width < 440 ? 134 : 146) : s(slotX(count - 1) - (count > 2 ? 28 : 0))
    // The battery's words are longer than drawn ("About", which is honest). When they come near the timer, it goes to
    // the middle of the room that is left.
    readonly property real batteryEnd: 48 + Math.ceil(ruler.advanceWidth)
    readonly property real timerX: !hasBattery ? 0 : stacked ? (width < 440 ? 84 : 110) : !three || batteryEnd + 16 <= slotX(1) ? slotX(1) : s((batteryEnd + slotX(2) - timer.wordsEnd) / 2)
    TextMetrics { id: ruler; text: info.batteryNote; font.pixelSize: 12; font.features: { "tnum": 1 } }

    HomeLine {
        shell: side.shell
        visible: side.stacked
        x: side.s(2); y: side.s(info.hasNotes ? 236 : 248); width: side.s(side.timerX - 6)
        path: info.batteryPath
        text: info.percent
        ink: info.sys.low ? side.look.warn : side.look.ink
        label: "Battery " + info.percent + ", " + info.batteryNote
        acts: true
        onActivated: side.open("system")
    }
    HomeLine {
        shell: side.shell
        visible: side.stacked && info.hasNotes
        x: side.s(2); y: side.s(260); width: side.s(side.timerX - 6)
        path: Icons.bellLine
        text: info.notesText
        label: info.notesSaid
        acts: true
        onActivated: info.openNotes()
    }
    Item {
        visible: side.hasBattery && !side.stacked
        y: side.s(236); width: side.three ? side.timerX : side.slotW; height: side.s(44)
        Way {
            x: side.s(-8); width: side.s(parent.width - 8); height: parent.height
            label: "Battery " + info.percent + ", " + info.batteryNote
            onActivated: side.open("system")
        }
        Icon { shell: side.shell; x: side.s(2); y: side.s(5); size: 34; path: info.batteryPath; color: info.sys.low ? side.look.warn : side.look.ink }
        Big { x: side.s(48); y: side.s(20 - baselineOffset); width: side.s(parent.width - 56); text: info.percent; color: info.sys.low ? side.look.warn : side.look.ink }
        Small { x: side.s(48); y: side.s(35 - height / 2); width: side.s(parent.width - 48); text: info.batteryNote }
    }
    Item {
        id: timer
        x: side.timerX; y: side.s(236); width: side.count === 1 || !side.three && side.hasBattery ? side.s(side.width - x) : side.s((side.stacked && info.clip ? side.clipX : side.three ? side.bellX : side.slotW) - x); height: side.s(44)
        readonly property real wordsEnd: 56 + Math.ceil(Math.max(digits.advanceWidth, small.advanceWidth))
        TextMetrics { id: digits; text: figures.text; font: figures.font }
        TextMetrics { id: small; text: under.text; font: under.font }
        readonly property var now: info.now
        // Stop has its place while the timer runs and the row has room for it
        readonly property bool stops: !now.idle && side.count < 3
        readonly property real textW: (stops ? Math.min(width, side.s(164)) : width) - (side.three ? 56 : 64)
        Way {
            x: side.s(52); width: side.s(timer.textW + 8); height: parent.height
            label: "Timer. " + (timer.now.idle ? "Start " + timer.now.spoken(timer.now.length) : timer.now.spoken(timer.now.rest) + " left")
            onActivated: side.open("timer")
        }
        TimerDial { id: dial; shell: side.shell; now: timer.now; shown: info.shown; width: side.s(44) }
        Big { id: figures; x: side.s(56); y: side.s(20 - baselineOffset); width: side.s(timer.textW); text: timer.now.idle ? timer.now.spoken(timer.now.length) : timer.now.digits(timer.now.rest); color: timer.now.paused ? side.look.ink2 : side.look.ink }
        Small { id: under; x: side.s(56); y: side.s(35 - height / 2); width: side.s(timer.textW); text: timer.now.idle ? "Start timer" : timer.now.paused ? "Paused" : "of " + timer.now.spoken(timer.now.length) }
        Button {
            shell: side.shell
            visible: timer.stops
            x: side.s(164); y: side.s(2); width: side.s(40); height: width; radius: width / 2
            fill: side.look.track
            path: Icons.stop
            iconSize: 18
            label: "Stop the timer"
            onActivated: timer.now.timer.stop()
        }
    }
    // the timer alone in the row: the arrow at the far end opens its page, as the arrows above do
    Way {
        visible: side.count === 1
        x: side.s(side.width - 32); y: side.s(236); width: side.s(40); height: side.s(44)
        label: "Timer page"
        onActivated: side.open("timer")
    }
    Caret { visible: side.count === 1; x: side.s(side.width - size); y: side.s(250) }

    Item {
        visible: side.bell
        x: side.bellX; y: side.s(236); width: side.s((side.count === 3 && info.clip ? side.clipX : side.width) - x); height: side.s(44)
        Way {
            x: side.s(-8); width: side.s(parent.width + 8); height: parent.height
            label: info.notesSaid
            onActivated: info.openNotes()
        }
        Icon { shell: side.shell; x: side.s(2); y: side.s(5); size: 34; path: Icons.bellLine; color: side.look.ink }
        Big { x: side.s(48); y: side.s(20 - baselineOffset); width: side.s(parent.width - 48); text: info.notesText }
        Small { x: side.s(48); y: side.s(35 - height / 2); width: side.s(parent.width - 48); text: info.notesNote }
        Caret { visible: side.count === 2; x: side.s(parent.width - size); y: side.s(14) }
    }

    Item {
        visible: !!info.clip
        x: side.clipX; y: side.s(236); width: side.s(side.width - x); height: side.s(44)
        Way {
            x: side.s(-8); width: side.s(parent.width + 8); height: parent.height
            label: info.clipNote + ", " + info.clipText
            onActivated: side.open("clipboard")
        }
        Icon { shell: side.shell; x: side.s(2); y: side.s(7); size: 30; path: Icons.clipboardLine; color: side.look.ink }
        Big { x: side.s(40); y: side.s(20 - baselineOffset); width: side.s(parent.width - 40); text: info.clipText }
        Small { x: side.s(40); y: side.s(35 - height / 2); width: side.s(parent.width - 40); text: info.clipNote }
    }
}
