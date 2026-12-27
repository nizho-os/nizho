// Dot date: the month, the day as a dot-matrix number and the weekday, in the locale's language.
// It follows the system clock and changes at midnight.
import QtQuick
import org.kde.plasma.plasmoid
import org.kde.plasma.core as PlasmaCore
import org.kde.plasma.clock
import org.nizho.dot

PlasmoidItem {
    id: root
    Plasmoid.backgroundHints: PlasmaCore.Types.NoBackground
    preferredRepresentation: fullRepresentation

    // trackSeconds is off: the date only needs the minute.
    Clock { id: clock; trackSeconds: false }

    readonly property var now: clock.dateTime

    fullRepresentation: DotFrame {
        DotTile {
            id: tile
            anchors.fill: parent
            kind: "w"

            Accessible.role: Accessible.StaticText
            Accessible.name: root.now.toLocaleDateString(Qt.locale(), Locale.LongFormat)

            readonly property var rows: Dot.cardRows(num.implicitHeight, tile.dpr)

            DotLabel {
                x: Dot.padding
                y: Dot.snap(Dot.capY, tile.dpr)
                width: parent.width - Dot.padding * 2
                text: Qt.locale().standaloneMonthName(root.now.getMonth(), Locale.ShortFormat)
                color: tile.sub
                elide: Text.ElideRight
            }
            DotNumber {
                id: num
                x: Dot.padding
                y: tile.rows.numY
                value: String(root.now.getDate())
                maxWidth: parent.width - Dot.padding * 2
                fg: tile.fg
            }
            DotLabel {
                x: Dot.padding
                y: tile.rows.footY
                width: parent.width - Dot.padding * 2
                text: Qt.locale().standaloneDayName(root.now.getDay(), Locale.LongFormat)
                color: tile.sub
                elide: Text.ElideRight
            }
        }
    }
}
