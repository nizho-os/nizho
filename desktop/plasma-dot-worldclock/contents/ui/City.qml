// One city of the Dot world clock: its zone's wall clock at a given instant, and what is shown for it.
// The zone's UTC offset comes from Plasma's own Clock (tzdata, DST included); the instant comes from the one
// DotMinute of the widget, so both cities and the local date are read from the same moment.
import QtQuick
import org.kde.plasma.clock
import "zones.js" as Zones

QtObject {
    id: city

    // IANA id; "" is this computer's own zone.
    property string zone: ""
    property real instant: 0
    property bool twelveHour: false
    // The local wall clock and UTC offset (seconds) the day difference is measured against.
    property var localWall: ({ year: 1970, month: 0, day: 1, hours: 0, minutes: 0 })
    property real localOffset: 0

    // timeZoneOffset is the text "UTC+09:00", not seconds (measured on Plasma 6.7). If it ever has another form
    // the offset is the difference of the two wall clocks Plasma reports, rounded to 15 minutes.
    property Clock clock: Clock { timeZone: city.zone === "" ? "Local" : city.zone; trackSeconds: false }
    property Clock reference: Clock { trackSeconds: false }

    readonly property real parsed: Zones.offsetSeconds(clock.timeZoneOffset)
    readonly property real offset: isNaN(parsed)
        ? localOffset + Math.round((Zones.wallSeconds(clock.dateTime) - Zones.wallSeconds(reference.dateTime)) / 900) * 900
        : parsed

    readonly property var wall: Zones.wallAt(instant, offset)
    readonly property int days: Zones.dayShift(wall, localWall)
    readonly property string name: Zones.city(clock.timeZone)
    readonly property string timeText: Zones.timeText(wall, twelveHour)
    readonly property string caption: name + (twelveHour ? " " + Zones.meridiem(wall) : "")
    readonly property string dayText: Zones.dayText(days)
    // The time as a person reads it, for the accessible name.
    readonly property string shown: twelveHour ? timeText + " " + Zones.meridiem(wall) : timeText
}
