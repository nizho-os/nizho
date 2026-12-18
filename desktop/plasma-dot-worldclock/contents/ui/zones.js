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

// 19800 -> "GMT+5:30", 32400 -> "GMT+9", -12600 -> "GMT-3:30" (with a real minus sign), 0 -> "GMT".
function gmtLabel(offsetSec) {
    if (offsetSec === 0)
        return "GMT"
    var abs = Math.abs(offsetSec)
    var h = Math.floor(abs / 3600)
    var m = Math.round((abs % 3600) / 60)
    return "GMT" + (offsetSec < 0 ? MINUS : "+") + h + (m > 0 ? ":" + (m < 10 ? "0" : "") + m : "")
}

// Seconds from midnight-based wall clock fields of a Date, read in the Date's own (local) fields.
function wallSeconds(d) {
    return Date.UTC(d.getFullYear(), d.getMonth(), d.getDate(), d.getHours(), d.getMinutes(), d.getSeconds()) / 1000
}

// How many calendar days the zone's date is ahead (+1 tomorrow) or behind (-1 yesterday) of the local date.
function dayDifference(zoneDate, localDate) {
    var z = Date.UTC(zoneDate.getFullYear(), zoneDate.getMonth(), zoneDate.getDate())
    var l = Date.UTC(localDate.getFullYear(), localDate.getMonth(), localDate.getDate())
    return Math.round((z - l) / 86400000)
}

// The caption under the time: "GMT+9 · 3 h 30 min ahead", "GMT-3:30 · 9 h behind, yesterday", "GMT+5:30 · same time".
function relation(zoneOffsetSec, localOffsetSec, dayDiff, i18n) {
    var tr = i18n || fill
    var diff = zoneOffsetSec - localOffsetSec
    var mins = Math.round(Math.abs(diff) / 60)
    var h = Math.floor(mins / 60)
    var m = mins % 60
    var span = h > 0 && m > 0 ? tr("%1 h %2 min", h, m) : (h > 0 ? tr("%1 h", h) : tr("%1 min", m))
    var how = diff === 0 ? tr("same time") : (diff > 0 ? tr("%1 ahead", span) : tr("%1 behind", span))
    var day = dayDiff > 0 ? ", " + tr("tomorrow") : (dayDiff < 0 ? ", " + tr("yesterday") : "")
    return gmtLabel(zoneOffsetSec) + " \u00b7 " + how + day
}
