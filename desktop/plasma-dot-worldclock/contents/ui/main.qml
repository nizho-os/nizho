// Dot world clock: the time in one city you choose, with how far it is from your own time.
// Offline only: the zones come from the system's tzdata, nothing is looked up.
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

    readonly property string zone: Plasmoid.configuration.timeZone
    readonly property bool configured: zone !== ""
    readonly property bool twelveHour: /a/i.test(Qt.locale().timeFormat(Locale.ShortFormat).replace(/'[^']*'/g, ""))

    // What Plasma's Clock gives for a zone other than the system's (measured on Plasma 6.7, 17 Dec 2026):
    //  - dateTime is a JS Date whose local-time fields (getHours(), Qt.formatTime) read the ZONE's wall clock,
    //    not the local one. Its instant is shifted, so its getTimezoneOffset() means nothing: do not add an
    //    offset to it, and do not use it as a point in time.
    //  - timeZoneOffset is not a number of seconds: it is the text "UTC+09:00" / "UTC-03:30".
    // So the shown time is read from zoneClock.dateTime's own fields as they are; the offsets come from parsing the text,
    // and if it ever has another form, from the difference of the two wall clocks (rounded to 15 minutes).
    Clock { id: zoneClock; timeZone: root.configured ? root.zone : "Local" }
    Clock { id: localClock }

    readonly property var zoneNow: zoneClock.dateTime
    readonly property var localNow: localClock.dateTime
    readonly property real parsedZone: Zones.offsetSeconds(zoneClock.timeZoneOffset)
    readonly property real parsedLocal: Zones.offsetSeconds(localClock.timeZoneOffset)
    readonly property real localOffset: isNaN(parsedLocal) ? -localNow.getTimezoneOffset() * 60 : parsedLocal
    readonly property real zoneOffset: isNaN(parsedZone)
        ? localOffset + Math.round((Zones.wallSeconds(zoneNow) - Zones.wallSeconds(localNow)) / 900) * 900
        : parsedZone

    readonly property string cityName: root.configured ? (Plasmoid.configuration.label !== "" ? Plasmoid.configuration.label : Zones.city(root.zone)) : ""

    // Qt's "h" is a 24-hour hour unless the same format has AM/PM, so the 12-hour hour is worked out here.
    readonly property string timeText: {
        var d = zoneNow
        var mm = (d.getMinutes() < 10 ? "0" : "") + d.getMinutes()
        if (twelveHour)
            return (d.getHours() % 12 === 0 ? 12 : d.getHours() % 12) + ":" + mm
        return (d.getHours() < 10 ? "0" : "") + d.getHours() + ":" + mm
    }

    function choose() {
        var action = Plasmoid.internalAction("configure")
        if (action)
            action.trigger()
    }

    fullRepresentation: DotFrame {
        DotTile {
            id: tile
            anchors.fill: parent
            kind: "w"
            interactive: !root.configured

            Accessible.role: root.configured ? Accessible.StaticText : Accessible.Button
            Accessible.name: root.configured
                ? i18n("%1, %2, %3", root.cityName, Qt.formatTime(root.zoneNow, Locale.ShortFormat),
                       Zones.relation(root.zoneOffset, root.localOffset, Zones.dayDifference(root.zoneNow, root.localNow), i18n))
                : i18n("Pick a city. Click to choose.")
            Accessible.onPressAction: root.choose()

            Text {
                x: Dot.padding
                y: Dot.padding
                width: parent.width - Dot.padding * 2
                text: root.configured
                    ? root.cityName.toUpperCase() + (root.twelveHour ? " " + Qt.formatTime(root.zoneNow, "AP").toUpperCase() : "")
                    : i18n("Pick a city")
                color: tile.fg
                font.family: Dot.labelFont
                font.capitalization: Font.AllUppercase
                font.hintingPreference: Font.PreferFullHinting
                font.pixelSize: Dot.captionSize
                elide: Text.ElideRight
            }

            DotNumber {
                visible: root.configured
                x: Dot.padding
                y: 62
                value: root.timeText
                maxWidth: parent.width - Dot.padding * 2
                fg: tile.fg
            }

            Text {
                x: Dot.padding
                width: parent.width - Dot.padding * 2
                anchors.bottom: parent.bottom
                anchors.bottomMargin: Dot.padding
                text: root.configured
                    ? Zones.relation(root.zoneOffset, root.localOffset, Zones.dayDifference(root.zoneNow, root.localNow), i18n)
                    : i18n("Click to choose")
                color: tile.fg
                font.family: Dot.labelFont
                font.capitalization: Font.AllUppercase
                font.hintingPreference: Font.PreferFullHinting
                font.pixelSize: Dot.captionSize
                wrapMode: Text.WordWrap
                maximumLineCount: 3
                elide: Text.ElideRight
            }

            MouseArea {
                anchors.fill: parent
                enabled: !root.configured
                cursorShape: enabled ? Qt.PointingHandCursor : Qt.ArrowCursor
                onClicked: { tile.forceActiveFocus(); root.choose() }
            }

            Keys.onSpacePressed: if (!root.configured) root.choose()
            Keys.onReturnPressed: if (!root.configured) root.choose()
            Keys.onEnterPressed: if (!root.configured) root.choose()
        }
    }
}
