import QtQuick
import "Icons.js" as Icons

// The narrow column at the right while a song is shown: the time, sound, brightness, the radios, the timer, and small
// lines for the battery, the notifications and a running timer's time left.
Item {
    id: side
    property var shell
    property bool shown: false
    HomeInfo { id: info; shell: side.shell; shown: side.shown }
    readonly property var look: shell.look
    function s(v) { return Math.round(v * shell.dpr) / shell.dpr }
    property Clock clock: Clock {}
    width: s(204); height: s(284)
    function focusFirst() { return false }

    BigTime { x: side.s(-2); shell: side.shell; clock: side.clock; room: side.width; size: 62; spacing: -2; base: 70 }
    Text {
        y: side.s(92 - height / 2); width: side.width
        textFormat: Text.PlainText
        elide: Text.ElideRight
        text: side.clock.longDay
        color: side.look.ink2
        font.pixelSize: 13
    }
    readonly property bool hasSound: info.sys.hasSound
    readonly property bool hasLight: light.there
    VolumeBar {
        shell: side.shell
        sys: info.sys
        y: side.s(side.hasLight ? 114 : 138); width: side.width; height: side.s(40)
    }
    BrightnessBar {
        id: light
        shell: side.shell
        screen: info.sys.screen
        y: side.s(side.hasSound ? 162 : 138); width: side.width; height: side.s(40)
    }
    Rect { shell: side.shell; y: side.s(216); width: side.width; height: 1 / side.shell.dpr; color: side.look.hair }

    Row {
        id: rounds
        y: side.s(232); spacing: side.s(8)
        HomeRound {
            shell: side.shell
            visible: info.netSwitch
            width: side.s(40); height: width
            on: info.netOn
            path: info.netPath
            label: info.netName + (on ? ", on" : ", off")
            onActivated: info.switchNet()
        }
        HomeRound {
            shell: side.shell
            visible: info.hasBt
            width: side.s(40); height: width
            on: info.btOn
            path: Icons.bluetoothBold
            label: "Bluetooth" + (on ? ", on" : ", off")
            onActivated: info.switchBt()
        }
        TimerDial { shell: side.shell; now: info.now; shown: info.shown; width: side.s(40) }
    }
    readonly property bool running: !info.now.idle
    readonly property real textX: rounds.width + 10
    // one, two or three lines, in the middle of the round buttons
    readonly property var lines: (info.sys.hasBattery ? ["battery"] : []).concat(info.hasNotes ? ["notes"] : [], running ? ["timer"] : [])
    function lineY(which) { return [242, 231, 221][lines.length - 1] + lines.indexOf(which) * (lines.length > 2 ? 21 : 22) }
    HomeLine {
        shell: side.shell
        visible: info.sys.hasBattery
        x: side.s(side.textX); width: side.s(side.width - x); y: visible ? side.s(side.lineY("battery")) : 0
        path: info.batteryPath
        text: info.percent
        ink: info.sys.low ? side.look.warn : side.look.ink
        label: "Battery " + text
    }
    HomeLine {
        shell: side.shell
        visible: info.hasNotes
        x: side.s(side.textX); width: side.s(side.width - x); y: visible ? side.s(side.lineY("notes")) : 0
        path: Icons.bellLine
        text: info.notesText
        label: info.notesSaid
        acts: true
        onActivated: info.openNotes()
    }
    HomeLine {
        shell: side.shell
        visible: side.running
        x: side.s(side.textX); width: side.s(side.width - x); y: visible ? side.s(side.lineY("timer")) : 0
        path: Icons.timerLine
        text: info.now.digits(info.now.rest)
        ink: info.now.paused ? side.look.ink2 : side.look.ink
        label: "Timer, " + info.now.spoken(info.now.rest) + " left"
    }
}
