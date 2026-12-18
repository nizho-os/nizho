// Dot clock: the desktop clock of the Dot style, 2 tiles wide (400 x 192). The city of the system's time zone,
// the time as a dot-matrix number and the date, at the rows of the approved wall. Follows the locale's
// 12/24-hour choice. Shows nothing else: no weather or other lookups.
import QtQuick
import org.kde.plasma.plasmoid
import org.kde.plasma.core as PlasmaCore
import org.kde.plasma.clock
import org.nizho.dot
import "text.js" as ClockText

PlasmoidItem {
    id: root
    Plasmoid.backgroundHints: PlasmaCore.Types.NoBackground
    preferredRepresentation: fullRepresentation

    Clock { id: clock; trackSeconds: false }

    readonly property var now: clock.dateTime
    readonly property bool twelveHour: /a/i.test(Qt.locale().timeFormat(Locale.ShortFormat).replace(/'[^']*'/g, ""))
    readonly property string timeText: ClockText.timeText(now, twelveHour)

    fullRepresentation: DotFrame {
        cols: 2
        rows: 1

        DotTile {
            id: tile
            anchors.fill: parent
            kind: "w"

            Accessible.role: Accessible.StaticText
            Accessible.name: i18n("Clock, %1, %2", root.timeText, Qt.formatDate(root.now, Locale.LongFormat))

            DotLabel {
                x: Dot.padding
                y: Dot.snap(Dot.capY, Screen.devicePixelRatio)
                text: ClockText.city(clock.timeZone) + (root.twelveHour ? " " + Qt.formatTime(root.now, "AP") : "")
                color: tile.sub
                elide: Text.ElideRight
                width: parent.width - Dot.padding * 2
            }
            DotNumber {
                x: Dot.padding
                y: Dot.snap(Dot.numY, Screen.devicePixelRatio)
                value: root.timeText
                maxWidth: parent.width - Dot.padding * 2
                fg: tile.fg
            }
            DotLabel {
                x: Dot.padding
                y: Dot.snap(Dot.footY, Screen.devicePixelRatio)
                text: Qt.formatDate(root.now, "ddd d MMM")
                color: tile.sub
            }
        }
    }
}
