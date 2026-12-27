// Dot volume: the default sound output's volume as a dot-matrix number and ten dots. Arrow keys, the scroll wheel or a
// click on a dot change it, 5 % a step, never past 100 %; M mutes and unmutes. A level above 100 % (up to 150) is shown
// as it is. Muted: the caption says MUTED and the dots go dim. No output device: "NO OUTPUT", dashes on an unlit matrix and ten unlit dots.
// Everything shown is read from Plasma's preferred sink; a change is asked for and the tile moves when the sink answers.
import QtQuick
import org.kde.plasma.plasmoid
import org.kde.plasma.core as PlasmaCore
import org.kde.plasma.private.volume as Vol
import org.nizho.dot
import "text.js" as Volume

PlasmoidItem {
    id: root
    Plasmoid.backgroundHints: PlasmaCore.Types.NoBackground
    preferredRepresentation: fullRepresentation

    readonly property var sink: Vol.PreferredDevice.sink
    readonly property bool hasSink: Volume.present(sink)
    readonly property bool muted: hasSink && sink.muted === true
    readonly property int pct: hasSink ? Volume.percent(sink.volume, Vol.PulseAudio.NormalVolume) : 0

    function setPercent(p) {
        if (hasSink && p !== pct)
            sink.volume = Volume.raw(p, Vol.PulseAudio.NormalVolume)
    }
    function step(direction, count) { if (hasSink) setPercent(Volume.stepTo(pct, direction, count)) }
    function dot(index) { if (hasSink) setPercent(Volume.dotPercent(index, Volume.dots)) }
    function toggleMute() { if (hasSink) sink.muted = !sink.muted }

    fullRepresentation: DotFrame {
        DotTile {
            id: tile
            anchors.fill: parent
            kind: "w"
            interactive: root.hasSink

            Accessible.role: root.hasSink ? Accessible.Slider : Accessible.StaticText
            Accessible.name: Volume.name(root.hasSink, i18n)
            Accessible.description: Volume.description(root.hasSink, root.muted, root.pct, i18n)
            Accessible.onIncreaseAction: root.step(1, 1)
            Accessible.onDecreaseAction: root.step(-1, 1)
            Accessible.onToggleAction: root.toggleMute()

            Keys.onRightPressed: root.step(1, 1)
            Keys.onUpPressed: root.step(1, 1)
            Keys.onLeftPressed: root.step(-1, 1)
            Keys.onDownPressed: root.step(-1, 1)
            Keys.onPressed: function (event) {
                if (event.key === Qt.Key_M && event.modifiers === Qt.NoModifier) {
                    root.toggleMute()
                    event.accepted = true
                }
            }

            WheelHandler {
                enabled: root.hasSink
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

            readonly property var rows: Dot.cardRows(num.implicitHeight, tile.dpr)

            DotLabel {
                x: Dot.padding
                y: Dot.snap(Dot.capY, tile.dpr)
                width: parent.width - Dot.padding * 2
                text: Volume.caption(root.hasSink, root.muted, i18n)
                color: tile.sub
            }

            // The number is at most the wall's size (dot pitch 12); three digits ("100", "150") get a smaller whole pitch to fit.
            DotNumberFit {
                id: num
                Accessible.ignored: true
                x: Dot.padding
                y: tile.rows.numY
                value: Volume.number(root.hasSink, root.pct)
                // From 100 % the leading 1 is three columns wide, so three digits fit at pitch 10.
                narrowOne: root.hasSink && root.pct >= 100
                // No output: the dashes sit on an unlit matrix (nothing is lit that is not known), in the bar's unlit colour.
                showUnlit: !root.hasSink
                dim: tile.dim
                maxWidth: Math.min(parent.width - Dot.padding * 2, columns * 12)
                fg: tile.fg
            }

            DotBar {
                id: bar
                Accessible.ignored: true
                x: Dot.padding
                y: tile.rows.footY
                count: Volume.dots
                on: Volume.lit(root.pct, root.muted, Volume.dots)
                fg: tile.fg
                dim: tile.dim
            }

            // A click or drag on the dots sets that level; the area is taller than the dots so it is easy to hit.
            MouseArea {
                enabled: root.hasSink
                x: bar.x
                y: bar.y - 12
                width: bar.width
                height: bar.height + 24
                cursorShape: Qt.PointingHandCursor
                property int last: -1
                function at(mouse) { return Volume.dotAt(mouse.x, bar.pitch, Volume.dots) }
                onPressed: function (mouse) { tile.forceActiveFocus(); last = at(mouse); root.dot(last) }
                onPositionChanged: function (mouse) {
                    if (pressed && at(mouse) !== last) {
                        last = at(mouse)
                        root.dot(last)
                    }
                }
            }
        }
    }
}
