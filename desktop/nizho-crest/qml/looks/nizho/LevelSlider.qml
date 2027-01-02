import QtQuick

// A level from 0 to `most` percent as one solid bar with its icon in it: drag, click, wheel or arrow keys.
Item {
    id: slider
    property var shell
    readonly property var look: shell.look
    property string label          // what a screen reader says
    property string path           // Phosphor path
    property real value: 0         // percent
    property real most: 100
    property real least: 0
    property bool faint: false     // muted: the level is kept, the bar is grey
    signal moved(real value)
    function s(v) { return Math.round(v * shell.dpr) / shell.dpr }
    function set(v) { var n = Math.round(Math.max(least, Math.min(most, v))); if (n !== Math.round(value) || faint) moved(n) }

    implicitHeight: s(40)
    activeFocusOnTab: true
    Accessible.role: Accessible.Slider
    Accessible.name: label + ", " + Math.round(value) + " percent" + (faint ? ", muted" : "")
    Accessible.focusable: true
    Accessible.onIncreaseAction: set(value + 5)
    Accessible.onDecreaseAction: set(value - 5)
    Keys.onPressed: (e) => {
        var by = ({ [Qt.Key_Right]: 5, [Qt.Key_Up]: 5, [Qt.Key_Left]: -5, [Qt.Key_Down]: -5, [Qt.Key_PageUp]: 20, [Qt.Key_PageDown]: -20 })[e.key]
        if (by === undefined) return
        slider.shell.keyboardUsed = true
        slider.set(slider.value + by)
        e.accepted = true
    }

    readonly property real full: s(width * Math.max(0, Math.min(1, value / most)))
    Rect { shell: slider.shell; anchors.fill: parent; radius: 12; color: slider.look.track }
    Rect {
        shell: slider.shell
        width: slider.full; height: parent.height
        visible: width > 0
        topLeftRadius: Math.min(12, width / 2); bottomLeftRadius: topLeftRadius
        topRightRadius: topLeftRadius; bottomRightRadius: topLeftRadius
        color: slider.faint ? slider.look.ink2 : slider.look.ink
    }
    Icon {
        shell: slider.shell
        x: slider.s(12); y: slider.s((parent.height - 20) / 2)
        size: 20
        path: slider.path
        color: slider.full >= 36 ? slider.look.face : slider.look.ink
    }
    Rect {
        shell: slider.shell
        x: -4; y: -4; width: parent.width + 8; height: parent.height + 8
        radius: 16
        color: "transparent"
        rim: slider.activeFocus && slider.shell.keyboardUsed ? 2 : 0
        rimColor: slider.look.accent
    }
    MouseArea {
        anchors.fill: parent
        preventStealing: true
        onPressed: (e) => { slider.shell.keyboardUsed = false; slider.forceActiveFocus(Qt.MouseFocusReason); slider.set(e.x / width * slider.most) }
        onPositionChanged: (e) => slider.set(e.x / width * slider.most)
        onWheel: (e) => slider.set(slider.value + (e.angleDelta.y > 0 ? 5 : -5))
    }
}
