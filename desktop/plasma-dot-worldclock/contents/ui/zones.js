.pragma library
// Time zone helpers for the Dot world clock. Pure functions so they can be tested without Plasma.
// `i18n` is Plasma's translation function; tests pass a stand-in that fills %1, %2 in order.

var MINUS = "\u2212"

function fill(s) {
    var args = Array.prototype.slice.call(arguments, 1)
    return s.replace(/%(\d)/g, function (m, n) { return args[n - 1] })
}

// "Asia/Kolkata" -> "Kolkata", "America/Argentina/Buenos_Aires" -> "Buenos Aires". The Etc zones use the POSIX
// sign, which is reversed: "Etc/GMT+5" is five hours BEHIND UTC, so it is named "GMT\u22125"; "Etc/GMT-9" -> "GMT+9".
function city(id) {
    var etc = /^Etc\/GMT([+\-])(\d{1,2})$/.exec(String(id))
    if (etc)
        return "GMT" + (etc[1] === "+" ? MINUS : "+") + Number(etc[2])
    var parts = String(id).split("/")
    return parts[parts.length - 1].replace(/_/g, " ")
}

function normalise(s) {
    return String(s).toLowerCase().replace(/_/g, " ").trim()
}

// The ids whose city part or whole id contains the query, ignoring case and "_" versus " ".
function filter(ids, query) {
    var q = normalise(query)
    if (q === "")
        return ids.slice()
    return ids.filter(function (id) {
        return normalise(city(id)).indexOf(q) >= 0 || normalise(id).indexOf(q) >= 0
    })
}

// "UTC+05:30" (what Plasma's Clock.timeZoneOffset holds) -> 19800. NaN if the text is not in that form.
function offsetSeconds(text) {
    var m = /^UTC([+\-\u2212])(\d{1,2}):(\d{2})$/.exec(String(text))
    if (!m)
        return NaN
    var sec = Number(m[2]) * 3600 + Number(m[3]) * 60
    return m[1] === "+" ? sec : -sec
}

// Seconds of a Date's wall-clock fields, read as if they were UTC (used only to compare two wall clocks).
function wallSeconds(d) {
    return Date.UTC(d.getFullYear(), d.getMonth(), d.getDate(), d.getHours(), d.getMinutes(), d.getSeconds()) / 1000
}

// The wall clock of a zone at one instant: `ms` since the epoch, `offsetSec` the zone's UTC offset at that instant
// (DST included). A plain object, not a Date, so the machine's own zone (and its DST gaps) can never move it.
function wallAt(ms, offsetSec) {
    var d = new Date(ms + offsetSec * 1000)
    return { year: d.getUTCFullYear(), month: d.getUTCMonth(), day: d.getUTCDate(),
             hours: d.getUTCHours(), minutes: d.getUTCMinutes() }
}

// How many calendar days the zone's date is ahead (+1 tomorrow) or behind (-1 yesterday) of the local date.
function dayShift(zoneWall, localWall) {
    var z = Date.UTC(zoneWall.year, zoneWall.month, zoneWall.day)
    var l = Date.UTC(localWall.year, localWall.month, localWall.day)
    return Math.round((z - l) / 86400000)
}

// "16:32", or "4:32" in 12-hour mode (0 and 12 are 12), from a wall clock.
function timeText(wall, twelveHour) {
    var mm = (wall.minutes < 10 ? "0" : "") + wall.minutes
    if (twelveHour)
        return (wall.hours % 12 === 0 ? 12 : wall.hours % 12) + ":" + mm
    return (wall.hours < 10 ? "0" : "") + wall.hours + ":" + mm
}

// "AM" or "PM" for the caption in 12-hour mode.
function meridiem(wall) { return wall.hours < 12 ? "AM" : "PM" }

// The day offset shown under the time: "+1", "\u22121" (a real minus), "" for the same day.
function dayText(days) {
    if (days === 0)
        return ""
    return (days > 0 ? "+" : MINUS) + Math.abs(days)
}

// The line under a city's name: "SAME DAY", "+1 DAY", "\u22121 DAY", "+2 DAYS" (a real minus). `tr` is Plasma's i18n.
function dayLabel(days, tr) {
    var tl = tr || fill
    if (days === 0)
        return tl("SAME DAY")
    var n = Math.abs(days)
    var sign = days > 0 ? "+" : MINUS
    return n === 1 ? tl("%1 DAY", sign + n) : tl("%1 DAYS", sign + n)
}

// What a screen reader says for one city: "Tokyo, 21:04, tomorrow". `shown` is the time as the user reads it.
function spoken(name, shown, days, i18n) {
    var tr = i18n || fill
    if (days === 0)
        return tr("%1, %2", name, shown)
    if (days === 1)
        return tr("%1, %2, tomorrow", name, shown)
    if (days === -1)
        return tr("%1, %2, yesterday", name, shown)
    return days > 0 ? tr("%1, %2, %3 days ahead", name, shown, days) : tr("%1, %2, %3 days behind", name, shown, -days)
}
