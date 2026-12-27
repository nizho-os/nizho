import QtQuick
import "Icons.js" as Icons

// The right of Home while no song is shown: the two radios, sound, brightness, and a row with battery and timer. What
// this computer has no part for is left out, and the rest takes its room.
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
    component Caret: Icon { size: 16; path: Icons.caretRight; color: side.look.ink2 }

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
        Rectangle {
            visible: !info.netSwitch
            width: side.s(48); height: width; radius: width / 2
            color: side.look.track
            Icon { x: side.s(13); y: side.s(13); size: 22; path: info.netPath; color: side.look.ink }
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
    Rectangle { y: side.s(220); width: side.width; height: 1 / side.shell.dpr; color: side.look.hair }

    // ---- battery, timer, and the copied item when that is switched on ----
    readonly property bool hasBattery: info.sys.hasBattery
    readonly property bool three: hasBattery && !!info.clip
    readonly property int count: 1 + (hasBattery ? 1 : 0) + (info.clip ? 1 : 0)
    readonly property real second: s(three ? width * 162 / 448 : width * 244 / 448)
    readonly property real slotW: count === 1 ? width : count === 3 ? s(width * 162 / 448) : second
    readonly property real timerX: hasBattery ? second : 0

    Item {
        visible: side.hasBattery
        y: side.s(236); width: side.slotW; height: side.s(44)
        Way {
            x: side.s(-8); width: side.s(parent.width - 8); height: parent.height
            label: "Battery " + info.percent + ", " + info.batteryNote
            onActivated: side.open("system")
        }
        Icon { x: side.s(2); y: side.s(5); size: 34; path: info.batteryPath; color: info.sys.low ? side.look.warn : side.look.ink }
        Big { x: side.s(48); y: side.s(20 - baselineOffset); width: side.s(parent.width - 56); text: info.percent; color: info.sys.low ? side.look.warn : side.look.ink }
        Small { x: side.s(48); y: side.s(35 - height / 2); width: side.s(parent.width - 56); text: info.batteryNote }
    }
    Item {
        id: timer
        x: side.timerX; y: side.s(236); width: side.hasBattery && !side.three ? side.s(side.width - x) : side.slotW; height: side.s(44)
        readonly property var now: info.now
        // Stop has its place while the timer runs and the row has room for it
        readonly property bool stops: !now.idle && side.count < 3
        readonly property real textW: (stops ? Math.min(width, side.s(164)) : width) - 64
        Way {
            x: side.s(52); width: side.s(timer.textW + 8); height: parent.height
            label: "Timer. " + (timer.now.idle ? "Start " + timer.now.spoken(timer.now.length) : timer.now.spoken(timer.now.rest) + " left")
            onActivated: side.open("timer")
        }
        TimerDial { id: dial; shell: side.shell; now: timer.now; shown: info.shown; width: side.s(44) }
        Big { x: side.s(56); y: side.s(20 - baselineOffset); width: side.s(timer.textW); text: timer.now.idle ? timer.now.spoken(timer.now.length) : timer.now.digits(timer.now.rest); color: timer.now.paused ? side.look.ink2 : side.look.ink }
        Small { x: side.s(56); y: side.s(35 - height / 2); width: side.s(timer.textW); text: timer.now.idle ? "Start timer" : timer.now.paused ? "Paused" : "of " + timer.now.spoken(timer.now.length) }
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
        visible: !!info.clip
        x: side.s(side.width * (side.three ? 324 : 244) / 448); y: side.s(236); width: side.s(side.width - x); height: side.s(44)
        Way {
            x: side.s(-8); width: side.s(parent.width + 8); height: parent.height
            label: info.clipNote + ", " + info.clipText
            onActivated: side.open("clipboard")
        }
        Icon { x: side.s(2); y: side.s(7); size: 30; path: Icons.clipboardLine; color: side.look.ink }
        Big { x: side.s(40); y: side.s(20 - baselineOffset); width: side.s(parent.width - 40); text: info.clipText }
        Small { x: side.s(40); y: side.s(35 - height / 2); width: side.s(parent.width - 40); text: info.clipNote }
    }
}
