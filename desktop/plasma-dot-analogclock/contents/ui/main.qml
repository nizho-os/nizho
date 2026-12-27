// Dot analog clock: the approved beaded face (face.js) drawn as dots, hour and minute hands only, local time.
// It updates once a minute from a single-shot timer on the minute boundary. "Large" makes it a 2 x 2 tile.
import QtQuick
import org.kde.plasma.plasmoid
import org.kde.plasma.core as PlasmaCore
import org.nizho.dot
import "face.js" as Face

PlasmoidItem {
    id: root
    Plasmoid.backgroundHints: PlasmaCore.Types.NoBackground
    preferredRepresentation: fullRepresentation

    readonly property bool large: Plasmoid.configuration.large
    DotMinute { id: time }

    fullRepresentation: DotFrame {
        cols: root.large ? 2 : 1
        rows: root.large ? 2 : 1
        DotTile {
            id: tile
            anchors.fill: parent
            kind: "w"

            Accessible.role: Accessible.StaticText
            Accessible.name: i18n("Clock, %1", Qt.formatTime(new Date(2000, 0, 1, time.hours, time.minutes), Locale.ShortFormat))

            // The face is 152 px on a 1x1 tile and 360 px on a 2x2, centred.
            readonly property int faceSize: root.large ? 360 : 152
            DotCells {
                x: Dot.snap((tile.width - tile.faceSize) / 2, tile.dpr)
                y: Dot.snap((tile.height - tile.faceSize) / 2, tile.dpr)
                width: tile.faceSize
                height: tile.faceSize
                dots: Face.dots(tile.faceSize, time.hours, time.minutes)
                colors: ({ fg: tile.fg, sub: tile.sub, tick: Dot.tick(tile.dark) })
            }
        }
    }
}
