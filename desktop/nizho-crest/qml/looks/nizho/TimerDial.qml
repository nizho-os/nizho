import QtQuick
import QtQuick.Shapes
import "../.."
import "Icons.js" as Icons

// The timer's ring of lines. A click starts it (the length used last, 25 minutes at first), pauses it, goes on.
Item {
    id: dial
    property var shell
    property var now              // TimerNow.qml
    property bool shown: false
    readonly property var look: shell.look
    function s(v) { return Math.round(v * shell.dpr) / shell.dpr }
    readonly property real part: now.idle ? 1 : now.length > 0 ? Math.max(0, Math.min(1, now.rest / now.length)) : 0
    readonly property int lit: Math.ceil(part * 36 * filled.at - 0.01)
    function act() { if (!now.timer) return; if (now.idle) now.timer.start(now.length); else if (now.running) now.timer.pause(); else now.timer.resume() }
    // at the start the ring fills, at the end it empties
    Spring {
        id: filled
        to: dial.now.idle ? 0 : 1
        seconds: dial.look.timing.smallS
        seen: dial.shown && dial.visible && !dial.shell.reduced
        frameS: dial.shell.frameS || 1 / 60
        slow: dial.shell.slow || 1
    }
    function ticks(from, to) {
        var out = [], c = width / 2, R = width / 2 - 2
        for (var i = from; i < to; i++) {
            var a = 2 * Math.PI * i / 36, x = Math.sin(a), y = -Math.cos(a)
            out.push([Qt.point(c + (R - 1) * x, c + (R - 1) * y), Qt.point(c + (R - 5) * x, c + (R - 5) * y)])
        }
        return out
    }
    height: width
    activeFocusOnTab: true
    Accessible.role: Accessible.Button
    Accessible.focusable: true
    Accessible.name: now.idle ? "Start the timer, " + now.spoken(now.length) : (now.paused ? "Resume timer, " : "Pause timer, ") + now.spoken(now.rest) + " left"
    Accessible.onPressAction: act()
    Keys.onReturnPressed: act()
    Keys.onEnterPressed: act()
    Keys.onSpacePressed: act()
    Rect {
        shell: dial.shell
        anchors.centerIn: parent; width: dial.width + 4; height: width; radius: width / 2
        color: "transparent"
        rim: dial.activeFocus && dial.shell.keyboardUsed || area.containsMouse ? 2 : 0
        rimColor: dial.activeFocus && dial.shell.keyboardUsed ? dial.look.accent : dial.look.track
    }
    Shape {
        anchors.fill: parent
        preferredRendererType: Shape.CurveRenderer
        ShapePath { strokeWidth: 2; capStyle: ShapePath.RoundCap; fillColor: "transparent"; strokeColor: dial.now.idle ? dial.look.rail : dial.look.track; PathMultiline { paths: dial.ticks(dial.lit, 36) } }
        ShapePath { strokeWidth: dial.lit > 0 ? 2 : -1; capStyle: ShapePath.RoundCap; fillColor: "transparent"; strokeColor: dial.now.paused ? dial.look.ink2 : dial.look.ink; PathMultiline { paths: dial.ticks(0, dial.lit) } }
    }
    Icon {
        shell: dial.shell
        size: dial.now.running ? 18 : 16
        x: dial.s((parent.width - size) / 2); y: dial.s((parent.height - size) / 2)
        path: dial.now.running ? Icons.pause : Icons.play
        color: dial.look.ink
    }
    MouseArea {
        id: area
        anchors.fill: parent
        hoverEnabled: true
        onClicked: { dial.shell.keyboardUsed = false; dial.act() }
        property bool held: false
        function hold(on) { if (on !== held) { held = on; dial.shell.overControls += on ? 1 : -1 } }
        onContainsMouseChanged: hold(containsMouse)
        Component.onDestruction: hold(false)
    }
}
