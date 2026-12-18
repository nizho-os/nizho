.pragma library

// The time as the Dot clock shows it. Qt's "h" is a 24-hour hour unless the same format has AM/PM, so the
// 12-hour hour is worked out here: 0 and 12 are 12, 13 is 1.
function timeText(d, twelveHour) {
    var mm = (d.getMinutes() < 10 ? "0" : "") + d.getMinutes()
    if (twelveHour)
        return (d.getHours() % 12 === 0 ? 12 : d.getHours() % 12) + ":" + mm
    return (d.getHours() < 10 ? "0" : "") + d.getHours() + ":" + mm
}
