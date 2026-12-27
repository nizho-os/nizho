.pragma library
// Time of day and calendar arithmetic shared by both widget looks. Pure functions, testable without Plasma.

// True when the locale's short time format has AM/PM. Quoted literals are ignored.
function isTwelveHour(format) { return /a/i.test(String(format).replace(/'[^']*'/g, "")) }

// Qt's "h" is a 24-hour hour unless the same format has AM/PM, so the 12-hour hour is worked out here: 0 and
// 12 are 12, 13 is 1.
function timeText(d, twelveHour) {
    var mm = (d.getMinutes() < 10 ? "0" : "") + d.getMinutes()
    if (twelveHour)
        return (d.getHours() % 12 === 0 ? 12 : d.getHours() % 12) + ":" + mm
    return (d.getHours() < 10 ? "0" : "") + d.getHours() + ":" + mm
}

// The city of a time zone id ("Asia/Kolkata" -> "Kolkata"). The Etc zones use the POSIX sign, which is
// reversed: "Etc/GMT+5" is five hours behind UTC and is named "GMT\u22125".
function city(id) {
    var etc = /^Etc\/GMT([+\-])(\d{1,2})$/.exec(String(id))
    if (etc)
        return "GMT" + (etc[1] === "+" ? "\u2212" : "+") + Number(etc[2])
    var parts = String(id).split("/")
    return parts[parts.length - 1].replace(/_/g, " ")
}

// Hand angles in degrees clockwise from 12 o'clock. The hour hand moves with the minutes; the minute hand
// moves with the seconds.
function handAngles(h, m, s) {
    return { hour: (h % 12 + m / 60) * 30, minute: (m + s / 60) * 6, second: s * 6 }
}

// The month of `date` as cells of a 7-column grid whose first column is weekday `firstDay` (0 = Sunday).
// lead: empty cells before the 1st; days: days in the month; rows: weeks the grid needs.
function monthGrid(date, firstDay) {
    var y = date.getFullYear(), m = date.getMonth()
    var lead = (new Date(y, m, 1).getDay() - firstDay + 7) % 7
    var days = new Date(y, m + 1, 0).getDate()
    return { lead: lead, days: days, rows: Math.ceil((lead + days) / 7) }
}
