// The Dot focus timer's tile: everything drawn and every key, wheel and click. `clock` is a TimerModel (the state and the
// clock); main.qml gives it the real one and the tests a model with a clock they set by hand.
import QtQuick
import org.nizho.dot
import org.nizho.widgets as Widgets
import "text.js" as Rules

DotTile {
    id: tile
    required property var clock
    property bool twelveHour: false
    // Plasma's translation functions (i18n, i18np); the tests pass stand-ins.
    required property var tr
    required property var trp
    kind: clock.mode === "running" ? "acc" : "w"
    interactive: true

    // On the accent tile the caption, the number and the foot are all ink: the caption grey is only for plain tiles.
    readonly property color textColour: clock.mode === "running" ? tile.fg : tile.sub
    readonly property var rows: Dot.cardRows(num.implicitHeight, tile.dpr)

    Accessible.role: Accessible.Button
    Accessible.name: Rules.accessibleName(clock.current, clock.now, tile.twelveHour, tr, trp)
    Accessible.description: Rules.accessibleDescription(clock.current, clock.now, trp)
    Accessible.onPressAction: clock.press()
    Accessible.onIncreaseAction: clock.step(1, 1)
    Accessible.onDecreaseAction: clock.step(-1, 1)

    Keys.onUpPressed: clock.step(1, 1)
    Keys.onDownPressed: clock.step(-1, 1)
    Keys.onSpacePressed: clock.press()
    Keys.onReturnPressed: clock.press()
    Keys.onEnterPressed: clock.press()
    Keys.onEscapePressed: function (event) {
        if (Rules.canReset(clock.current))
            clock.reset()
        else
            event.accepted = false
    }

    WheelHandler {
        enabled: Rules.canSet(clock.current)
        acceptedDevices: PointerDevice.Mouse | PointerDevice.TouchPad
        property real rest: 0
        onWheel: function (event) {
            rest += event.angleDelta.y
            var notches = Math.trunc(rest / 120)
            if (notches !== 0) {
                rest -= notches * 120
                clock.step(notches > 0 ? 1 : -1, Math.abs(notches))
            }
        }
    }

    Widgets.PressArea {
        anchors.fill: parent
        onClicked: { tile.forceActiveFocus(); clock.press() }
    }

    DotLabel {
        x: Dot.padding
        y: Dot.snap(Dot.capY, tile.dpr)
        width: parent.width - Dot.padding * 2
        text: Rules.caption(clock.current, tr)
        color: tile.textColour
    }

    DotNumber {
        id: num
        Accessible.ignored: true
        x: Dot.padding
        y: tile.rows.numY
        value: Rules.clockText(clock.left)
        fg: tile.fg
    }

    // The arrows are always there while the length can be set, so setting it needs no hidden gesture.
    Repeater {
        model: Rules.canSet(clock.current) ? [1, -1] : []
        Item {
            required property int modelData
            readonly property bool up: modelData > 0
            x: tile.width - Dot.padding - 4 - arrow.implicitWidth
            y: tile.rows.numY + Dot.snap((num.implicitHeight - 64) / 2, tile.dpr) + (up ? 0 : 42)
            width: arrow.implicitWidth
            height: arrow.implicitHeight
            Accessible.role: Accessible.Button
            Accessible.name: up ? tr("One minute more") : tr("One minute less")
            Accessible.onPressAction: clock.step(modelData, 1)
            DotArrow {
                id: arrow
                up: parent.up
                fg: tile.fg
            }
            MouseArea {
                x: -10; y: -8; width: parent.width + 20; height: parent.height + 16
                cursorShape: Qt.PointingHandCursor
                onClicked: { tile.forceActiveFocus(); clock.step(parent.modelData, 1) }
            }
        }
    }

    DotLabel {
        x: Dot.padding
        y: tile.rows.footY
        width: parent.width - Dot.padding * 2
        text: Rules.foot(clock.current, tile.activeFocus, tile.twelveHour, tr)
        color: tile.textColour
    }
}
