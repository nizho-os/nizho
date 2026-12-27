.pragma library
// The words on the Dot battery tile. Pure functions so they can be tested without Plasma.
// `state` is one of "charging", "discharging", "full", "idle" (Plasma's NoCharge); main.qml maps the enum.
// `i18n` and `i18np` are Plasma's translation functions; tests pass simple stand-ins.

function parts(remainingMsec) {
    var minutes = Math.floor(remainingMsec / 60000)
    return { hours: Math.floor(minutes / 60), minutes: minutes % 60, total: minutes }
}

function keptAtThreshold(pluggedIn, threshold, percent) {
    return pluggedIn && threshold > 0 && threshold < 100 && percent >= threshold - 1
}

// The line under the number.
function status(hasInternal, state, pluggedIn, remainingMsec, percent, threshold, i18n) {
    if (!hasInternal)
        return i18n("No battery")
    if (state === "discharging") {
        if (!(remainingMsec > 0))
            return i18n("Working out time left")
        var p = parts(remainingMsec)
        if (p.total < 1)
            return i18n("less than a minute left")
        if (p.hours === 0)
            return i18n("about %1 min left", p.minutes)
        if (p.minutes === 0)
            return i18n("about %1 h left", p.hours)
        return i18n("about %1 h %2 min left", p.hours, p.minutes)
    }
    if (state === "charging")
        return i18n("Charging")
    if (state === "full")
        return i18n("Plugged in, full")
    if (pluggedIn)
        return keptAtThreshold(pluggedIn, threshold, percent)
            ? i18n("Plugged in, kept at %1%", threshold)
            : i18n("Plugged in, not charging")
    return i18n("Not charging")
}

// The short line under the number on the tile: at most 10 characters, upper case. The time is PowerDevil's own
// smoothed estimate passed in as remainingMsec, shown with a leading ~ because it is an estimate; 0 or missing never turns into a guess, it says "ON BATTERY".
function short(hasInternal, state, pluggedIn, remainingMsec, percent, threshold, i18n) {
    if (!hasInternal)
        return i18n("NO BATTERY")
    if (state === "discharging") {
        if (!(remainingMsec > 0))
            return i18n("ON BATTERY")
        var p = parts(remainingMsec)
        if (p.total < 1)
            return i18n("UNDER 1M")
        if (p.hours === 0)
            return i18n("~%1M", p.minutes)
        if (p.minutes === 0)
            return i18n("~%1H", p.hours)
        return i18n("~%1H %2M", p.hours, p.minutes)
    }
    if (state === "charging")
        return i18n("CHARGING")
    if (state === "full")
        return i18n("FULL")
    if (pluggedIn)
        return keptAtThreshold(pluggedIn, threshold, percent) ? i18n("LIMIT %1%", threshold) : i18n("PLUGGED IN")
    return i18n("ON BATTERY")
}

// The same thing in full words for a screen reader.
function accessible(hasInternal, state, pluggedIn, remainingMsec, percent, threshold, i18n, i18np) {
    if (!hasInternal)
        return i18n("No battery")
    var head = i18n("Battery %1 percent", percent)
    if (state === "discharging" && remainingMsec > 0) {
        var p = parts(remainingMsec)
        if (p.total < 1)
            return head + ", " + i18n("less than a minute left")
        var words
        if (p.hours === 0)
            words = i18np("%1 minute", "%1 minutes", p.minutes)
        else if (p.minutes === 0)
            words = i18np("%1 hour", "%1 hours", p.hours)
        else
            words = i18n("%1 and %2", i18np("%1 hour", "%1 hours", p.hours), i18np("%1 minute", "%1 minutes", p.minutes))
        return head + ", " + i18n("about %1 left", words)
    }
    return head + ", " + status(hasInternal, state, pluggedIn, remainingMsec, percent, threshold, i18n)
}
