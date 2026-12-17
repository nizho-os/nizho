// Dot analog clock: hour, minute and an optional second hand on a round Dot tile, local time.
// The second hand takes the cobalt mark of the tile; it is off when "Show the seconds hand" is off.
import QtQuick
import org.kde.plasma.plasmoid
import org.kde.plasma.core as PlasmaCore
import org.kde.plasma.clock
import org.nizho.dot
import "hands.js" as Hands

PlasmoidItem {
    id: root
    Plasmoid.backgroundHints: PlasmaCore.Types.NoBackground
    preferredRepresentation: fullRepresentation

    readonly property bool showSeconds: Plasmoid.configuration.showSeconds
    Clock { id: clock; trackSeconds: root.showSeconds }

    readonly property var now: clock.dateTime
    readonly property var angle: Hands.angles(now.getHours(), now.getMinutes(), showSeconds ? now.getSeconds() : 0)

    fullRepresentation: DotFrame {
        DotTile {
            id: tile
            anchors.fill: parent
            shape: "circle"
            kind: "w"

            Accessible.role: Accessible.StaticText
            Accessible.name: i18n("Clock, %1", Qt.formatTime(root.now, Locale.ShortFormat))

            // Each hand is drawn pointing up from the centre and turned about its bottom middle.
            Rectangle {
                width: 4; height: 28; radius: 2
                color: tile.fg
                x: tile.width / 2 - width / 2
                y: tile.height / 2 - height
                transformOrigin: Item.Bottom
                rotation: root.angle.hour
            }
            Rectangle {
                width: 3; height: 40; radius: 1.5
                color: tile.fg
                x: tile.width / 2 - width / 2
                y: tile.height / 2 - height
                transformOrigin: Item.Bottom
                rotation: root.angle.minute
            }
            Rectangle {
                visible: root.showSeconds
                width: 1.5; height: 44
                color: Dot.mark(tile.kind, tile.dark)
                x: tile.width / 2 - width / 2
                y: tile.height / 2 - height
                transformOrigin: Item.Bottom
                rotation: root.angle.second
            }
            Rectangle {
                width: 8; height: 8; radius: 4
                color: tile.fg
                x: tile.width / 2 - 4
                y: tile.height / 2 - 4
            }
        }
    }
}
