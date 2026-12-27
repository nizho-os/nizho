.pragma library
.import org.nizho.widgets 1.0 as Widgets
// The words on the Ribbon widgets, as in the approved stills. Pure functions; `i18n` is Plasma's translation
// function, tests pass a stand-in.

// "Today", "Tomorrow" or "Yesterday" for a zone whose date differs from the local one by dayDiff days.
function dayWord(dayDiff, i18n) {
    if (dayDiff > 0)
        return i18n("Tomorrow")
    if (dayDiff < 0)
        return i18n("Yesterday")
    return i18n("Today")
}

// "3 h 30 min ahead", "5 h 30 min behind", "Same time".
function difference(zoneOffsetSec, localOffsetSec, i18n) {
    var diff = zoneOffsetSec - localOffsetSec
    if (diff === 0)
        return i18n("Same time")
    var span = Widgets.ZoneMath.spanWords(diff, i18n)
    return diff > 0 ? i18n("%1 ahead", span) : i18n("%1 behind", span)
}

// The line under a city in the list: the difference, with the day first when it is another day.
function cityLine(zoneOffsetSec, localOffsetSec, dayDiff, i18n) {
    var d = difference(zoneOffsetSec, localOffsetSec, i18n)
    if (dayDiff === 0)
        return d
    if (zoneOffsetSec !== localOffsetSec)
        d = d.charAt(0).toLowerCase() + d.slice(1)
    return i18n("%1, %2", dayWord(dayDiff, i18n), d)
}

// The line under the battery percentage. state: "charging", "discharging", "full" or "idle". A time is the
// system's own estimate and is always shown with "About"; none is never turned into a guess.
function batteryCaption(hasInternal, state, pluggedIn, remainingMsec, percent, threshold, i18n) {
    if (!hasInternal)
        return i18n("No battery")
    if (state === "discharging") {
        if (!(remainingMsec > 0))
            return i18n("Working out time left")
        var p = Widgets.BatteryMath.parts(remainingMsec)
        if (p.total < 1)
            return i18n("Less than a minute left")
        if (p.hours === 0)
            return i18n("About %1 min left", p.minutes)
        if (p.minutes === 0)
            return i18n("About %1 h left", p.hours)
        return i18n("About %1 h %2 min left", p.hours, p.minutes)
    }
    if (state === "charging")
        return i18n("Charging")
    if (Widgets.BatteryMath.keptAtThreshold(pluggedIn, threshold, percent))
        return i18n("Charge limit %1%", threshold)
    if (state === "full")
        return i18n("Plugged in, full")
    if (pluggedIn)
        return i18n("Plugged in, not charging")
    return i18n("Not charging")
}

// The icon beside the word "Battery": "" while running on the battery.
function batteryIcon(hasInternal, state, pluggedIn) {
    if (!hasInternal)
        return ""
    if (state === "charging")
        return "lightning"
    return pluggedIn ? "plug" : ""
}

function modeName(id, i18n) {
    switch (id) {
    case "power-saver": return i18n("Power saver")
    case "balanced": return i18n("Balanced")
    case "performance": return i18n("Performance")
    default: return String(id).replace(/-/g, " ")
    }
}

function modeIcon(id) {
    return id === "power-saver" ? "leaf" : id === "performance" ? "lightning" : "gauge"
}
