// Dot world clock: two cities on a 2 x 1 tile, one row each. Each shows its name, whether its date differs from yours
// (SAME DAY, +1 DAY, -1 DAY) and its time as a dot-matrix number (12 or 24 hour as the system's setting).
// Starts with this computer's time zone and UTC; the cities are set in the widget's settings from the system's
// own zone list. Offline. It updates once a minute from a single-shot timer on the minute boundary.
import QtQuick
import org.kde.plasma.plasmoid
import org.kde.plasma.core as PlasmaCore
import org.kde.plasma.clock
import org.nizho.dot
import "zones.js" as Zones

PlasmoidItem {
    id: root
    Plasmoid.backgroundHints: PlasmaCore.Types.NoBackground
    preferredRepresentation: fullRepresentation

    readonly property bool twelveHour: /a/i.test(Qt.locale().timeFormat(Locale.ShortFormat).replace(/'[^']*'/g, ""))

    DotMinute { id: time }
    Clock { id: here; trackSeconds: false }
    readonly property real parsedLocal: Zones.offsetSeconds(here.timeZoneOffset)
    readonly property real localOffset: isNaN(parsedLocal) ? -new Date(time.instant).getTimezoneOffset() * 60 : parsedLocal
    readonly property var localWall: Zones.wallAt(time.instant, localOffset)

    City {
        id: first
        zone: Plasmoid.configuration.zoneFirst
        instant: time.instant
        twelveHour: root.twelveHour
        localWall: root.localWall
        localOffset: root.localOffset
    }
    City {
        id: second
        zone: Plasmoid.configuration.zoneSecond
        instant: time.instant
        twelveHour: root.twelveHour
        localWall: root.localWall
        localOffset: root.localOffset
    }

    fullRepresentation: DotFrame {
        cols: 2
        rows: 1

        WorldClockTile {
            anchors.fill: parent
            cities: [first, second]
            tr: i18n
        }
    }
}
