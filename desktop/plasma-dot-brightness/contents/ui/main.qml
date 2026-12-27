// Dot brightness: the screen's backlight as a row of 24 dots. It controls the built-in display when Plasma lists one
// (else the first display it lists) and says which in the screen reader name. Arrow keys, the scroll wheel or a click
// on a dot change it, about 4 % a step. The number and the dots only ever show what the display reports back: a change
// is asked for, and the tile moves when the display answers. No display it can adjust: the same rows with the sun grey, no dot lit and the words as the foot.
import QtQuick
import org.kde.plasma.plasmoid
import org.kde.plasma.core as PlasmaCore
import org.kde.plasma.private.brightnesscontrolplugin as BC
import org.kde.kitemmodels as KItemModels
import org.nizho.dot
import "text.js" as Bright

PlasmoidItem {
    id: root
    Plasmoid.backgroundHints: PlasmaCore.Types.NoBackground
    preferredRepresentation: fullRepresentation

    BC.ScreenBrightnessControl { id: sb }

    // Every display Plasma lists, read from its model whenever the model changes (no polling).
    property var displays: []
    function refresh() {
        var m = sb.displays
        var names = ["displayName", "label", "isInternal", "brightness", "maxBrightness"]
        var out = []
        if (m && m.KItemModels) {
            var roles = names.map(function (n) { return m.KItemModels.KRoleNames.role(n) })
            for (var i = 0; i < m.rowCount(); i++) {
                var ix = m.index(i, 0)
                out.push({ name: m.data(ix, roles[0]), label: m.data(ix, roles[1]), isInternal: m.data(ix, roles[2]),
                           brightness: m.data(ix, roles[3]), max: m.data(ix, roles[4]) })
            }
        }
        root.displays = out
    }
    Component.onCompleted: refresh()
    Connections {
        target: sb.displays
        function onDataChanged() { root.refresh() }
        function onModelReset() { root.refresh() }
        function onRowsInserted() { root.refresh() }
        function onRowsRemoved() { root.refresh() }
        function onRowsMoved() { root.refresh() }
        function onLayoutChanged() { root.refresh() }
    }

    readonly property var display: Bright.pick(displays)
    readonly property bool canAdjust: Bright.adjustable(sb.isBrightnessAvailable, display)

    function ask(value) {
        if (canAdjust && value !== display.brightness)
            sb.setBrightness(display.name, value)
    }
    function step(direction, count) { if (canAdjust) ask(Bright.stepValue(display, direction, count)) }
    function dot(index) { if (canAdjust) ask(Bright.dotValue(display, index, Bright.dots)) }

    fullRepresentation: DotFrame {
        cols: 2
        rows: 1

        DotTile {
            id: tile
            anchors.fill: parent
            kind: "w"
            interactive: root.canAdjust

            Accessible.role: root.canAdjust ? Accessible.Slider : Accessible.StaticText
            Accessible.name: Bright.name(root.canAdjust ? root.display : null, i18n)
            Accessible.description: root.canAdjust ? Bright.description(root.display, i18n) : ""
            Accessible.onIncreaseAction: root.step(1, 1)
            Accessible.onDecreaseAction: root.step(-1, 1)

            Keys.onRightPressed: root.step(1, 1)
            Keys.onUpPressed: root.step(1, 1)
            Keys.onLeftPressed: root.step(-1, 1)
            Keys.onDownPressed: root.step(-1, 1)

            WheelHandler {
                enabled: root.canAdjust
                acceptedDevices: PointerDevice.Mouse | PointerDevice.TouchPad
                property real rest: 0
                onWheel: function (event) {
                    rest += event.angleDelta.y
                    var notches = Math.trunc(rest / 120)
                    if (notches !== 0) {
                        rest -= notches * 120
                        root.step(notches > 0 ? 1 : -1, Math.abs(notches))
                    }
                }
            }

            // The wall's rows for a 48 px icon: it sits in the number band; the percentage is the foot.
            readonly property var rows: Dot.cardRows(48, tile.dpr)
            readonly property real iconX: Dot.padding
            readonly property real barX: Dot.padding + 48 + 20

            DotLabel {
                x: Dot.padding
                y: Dot.snap(Dot.capY, tile.dpr)
                text: i18n("BRIGHTNESS")
                color: tile.sub
            }

            // The rows stay as an adjustable screen has them; when it is not adjustable the sun is the secondary colour and
            // no dot is lit.
            DotIcon {
                x: tile.iconX
                y: tile.rows.numY
                name: "sun"
                fg: root.canAdjust ? tile.fg : tile.sub
            }

            DotBar {
                id: bar
                Accessible.ignored: true
                x: tile.barX
                y: tile.rows.numY + Dot.snap((48 - implicitHeight) / 2, tile.dpr)
                count: Bright.dots
                on: root.canAdjust ? Bright.lit(Bright.percent(root.display), Bright.dots) : 0
                fg: tile.fg
                dim: tile.dim
            }

            // A click or drag on the dots sets that level. The area is taller than the dots so it is easy to hit.
            MouseArea {
                enabled: root.canAdjust
                x: bar.x
                y: bar.y - 16
                width: bar.width
                height: bar.height + 32
                cursorShape: Qt.PointingHandCursor
                property int last: -1
                function at(mouse) { return Bright.dotAt(mouse.x, bar.pitch, Bright.dots) }
                onPressed: function (mouse) { tile.forceActiveFocus(); last = at(mouse); root.dot(last) }
                onPositionChanged: function (mouse) {
                    if (pressed && at(mouse) !== last) {
                        last = at(mouse)
                        root.dot(last)
                    }
                }
            }

            DotLabel {
                x: Dot.padding
                y: tile.rows.footY
                width: parent.width - Dot.padding * 2
                text: root.canAdjust ? Bright.foot(root.display, i18n) : Bright.unavailable(i18n)
                color: tile.sub
                elide: Text.ElideRight
            }
        }
    }
}
