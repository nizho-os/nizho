import QtQuick
import "Icons.js" as Icons

// The narrow column at the right while a song is shown: the time, sound, brightness, the radios, the timer, the
// battery. A running timer's time left stands below the battery.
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
    Rectangle { y: side.s(216); width: side.width; height: 1 / side.shell.dpr; color: side.look.hair }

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
    component Line: Item {
        property string path
        property alias text: words.text
        property color ink: side.look.ink
        x: side.s(side.textX); width: side.s(side.width - x); height: side.s(20)
        Icon { size: 20; path: parent.path; color: parent.ink }
        Text {
            id: words
            x: side.s(24); y: side.s(10 - height / 2); width: side.s(parent.width - x)
            textFormat: Text.PlainText
            elide: Text.ElideRight
            color: parent.ink
            font.pixelSize: 13
            font.weight: Font.Medium
            font.features: { "tnum": 1 }
        }
    }
    Line {
        visible: info.sys.hasBattery
        y: side.s(side.running ? 231 : 242)
        path: info.batteryPath
        text: info.percent
        ink: info.sys.low ? side.look.warn : side.look.ink
        Accessible.role: Accessible.StaticText
        Accessible.name: "Battery " + text
    }
    Line {
        visible: side.running
        y: side.s(info.sys.hasBattery ? 253 : 242)
        path: Icons.timerLine
        text: info.now.digits(info.now.rest)
        ink: info.now.paused ? side.look.ink2 : side.look.ink
        Accessible.role: Accessible.StaticText
        Accessible.name: "Timer, " + info.now.spoken(info.now.rest) + " left"
    }
}
