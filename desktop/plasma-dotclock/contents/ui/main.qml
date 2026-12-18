// Dot clock: the desktop clock of the Dot style. Big hours and minutes in "Nizho Dot"
// (the round-dot Doto instance in /usr/share/fonts/nizho-doto) and a date line, on a
// Dot tile (3 tiles wide, 382 x 118). Follows the locale's 12/24-hour choice. Shows nothing
// else: no weather or other lookups.
import QtQuick
import org.kde.plasma.plasmoid
import org.kde.plasma.core as PlasmaCore
import org.nizho.dot
import "text.js" as ClockText

PlasmoidItem {
    id: root
    Plasmoid.backgroundHints: PlasmaCore.Types.NoBackground
    preferredRepresentation: fullRepresentation

    property date now: new Date()
    readonly property bool twelveHour: /a/i.test(Qt.locale().timeFormat(Locale.ShortFormat).replace(/'[^']*'/g, ""))

    Timer {
        interval: 1000
        running: true
        repeat: true
        triggeredOnStart: true
        onTriggered: root.now = new Date()
    }

    fullRepresentation: DotFrame {
        cols: 3
        rows: 1

        DotTile {
            id: tile
            anchors.fill: parent
            kind: "w"

            Text {
                x: Dot.padding
                y: Dot.padding - 4
                width: parent.width - Dot.padding * 2
                height: parent.height - Dot.padding * 2 - 14
                text: ClockText.timeText(root.now, root.twelveHour)
                font.family: Dot.numberFont
                font.pixelSize: 200
                minimumPixelSize: 24
                fontSizeMode: Text.Fit
                horizontalAlignment: Text.AlignLeft
                verticalAlignment: Text.AlignVCenter
                color: tile.fg
            }
            Row {
                x: Dot.padding
                anchors.bottom: parent.bottom
                anchors.bottomMargin: Dot.padding
                spacing: 8
                Rectangle {
                    width: 7
                    height: 7
                    radius: 3.5
                    anchors.verticalCenter: parent.verticalCenter
                    color: Dot.mark("w", tile.dark)
                }
                Text {
                    text: Qt.formatDate(root.now, "ddd d MMM").toUpperCase()
                          + (root.twelveHour ? "  " + Qt.formatTime(root.now, "AP") : "")
                    font.family: Dot.labelFont
                    font.capitalization: Font.AllUppercase
                    font.hintingPreference: Font.PreferFullHinting
                    font.pixelSize: Dot.captionSize
                    color: tile.fg
                }
            }
        }
    }
}
