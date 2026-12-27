// The local time, from the same clock Plasma's own applets use. It follows the locale's 12/24-hour choice.
//
// plasma-api: org.kde.plasma.clock Clock dateTime timeZone trackSeconds
//
// SPDX-License-Identifier: GPL-3.0-or-later

import QtQuick
import org.kde.plasma.clock
import "TimeMath.js" as TimeMath

Item {
    id: data

    property alias trackSeconds: clock.trackSeconds
    readonly property var now: clock.dateTime
    readonly property var zoneId: clock.timeZone
    readonly property string city: TimeMath.city(clock.timeZone)
    readonly property bool twelveHour: TimeMath.isTwelveHour(Qt.locale().timeFormat(Locale.ShortFormat))
    readonly property string timeText: TimeMath.timeText(now, twelveHour)

    Clock { id: clock; trackSeconds: false }
}
