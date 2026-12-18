// Dot date: the day of the month in a big serif number and the weekday below it, in the locale's language.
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
            Accessible.name: Qt.formatDate(root.now, Locale.LongFormat)

            Text {
                x: Dot.padding
                y: Dot.padding
                text: String(root.now.getDate())
                color: tile.fg
                font.family: "Noto Serif"
                font.pixelSize: 54
                lineHeightMode: Text.FixedHeight
                lineHeight: 54
            }
            Text {
                x: Dot.padding
                anchors.bottom: parent.bottom
                anchors.bottomMargin: Dot.padding
                text: Qt.locale().dayName(root.now.getDay(), Locale.LongFormat).toUpperCase()
                color: tile.fg
                font.family: Dot.labelFont
                font.capitalization: Font.AllUppercase
                font.hintingPreference: Font.PreferFullHinting
                font.pixelSize: Dot.captionSize
            }
        }
    }
}
