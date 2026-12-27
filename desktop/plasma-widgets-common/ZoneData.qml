// The time in another time zone and how far it is from local time. Offline: the zones come from the system's
// tzdata, nothing is looked up.
//
// plasma-api: org.kde.plasma.clock Clock dateTime timeZone timeZoneOffset
//
// SPDX-License-Identifier: GPL-3.0-or-later

import QtQuick
import org.kde.plasma.clock
import "ZoneMath.js" as ZoneMath
import "TimeMath.js" as TimeMath

Item {
    id: data

    // A tzdata id such as "Asia/Tokyo"; "" means not chosen.
    property string zone: ""
    // The name to show instead of the zone's city.
    property string label: ""
    readonly property bool configured: zone !== ""

    // What Plasma's Clock gives for a zone other than the system's (measured on Plasma 6.7, 17 Dec 2026):
    //  - dateTime is a JS Date whose local-time fields (getHours(), Qt.formatTime) read the ZONE's wall clock,
    //    not the local one. Its instant is shifted, so its getTimezoneOffset() means nothing: do not add an
    //    offset to it, and do not use it as a point in time.
    //  - timeZoneOffset is not a number of seconds: it is the text "UTC+09:00" / "UTC-03:30".
    // So the shown time is read from zoneClock.dateTime's own fields as they are; the offsets come from parsing the text,
    // and if it ever has another form, from the difference of the two wall clocks (rounded to 15 minutes).
    Clock { id: zoneClock; timeZone: data.configured ? data.zone : "Local" }
    Clock { id: localClock }

    readonly property var zoneNow: zoneClock.dateTime
    readonly property var localNow: localClock.dateTime
    readonly property real parsedZone: ZoneMath.offsetSeconds(zoneClock.timeZoneOffset)
    readonly property real parsedLocal: ZoneMath.offsetSeconds(localClock.timeZoneOffset)
    readonly property real localOffset: isNaN(parsedLocal) ? -localNow.getTimezoneOffset() * 60 : parsedLocal
    readonly property real zoneOffset: isNaN(parsedZone)
        ? localOffset + Math.round((ZoneMath.wallSeconds(zoneNow) - ZoneMath.wallSeconds(localNow)) / 900) * 900
        : parsedZone
    readonly property int dayDiff: ZoneMath.dayDifference(zoneNow, localNow)

    readonly property string cityName: configured ? (label !== "" ? label : ZoneMath.city(zone)) : ""
    readonly property bool twelveHour: TimeMath.isTwelveHour(Qt.locale().timeFormat(Locale.ShortFormat))
    readonly property string timeText: TimeMath.timeText(zoneNow, twelveHour)
}
