.pragma library
// The words and the choice of next mode for the Dot power mode tile. Pure functions, testable without Plasma.
// `i18n` is Plasma's translation function; tests pass a stand-in.

function label(id, i18n) {
    switch (id) {
    case "power-saver": return i18n("POWER SAVER")
    case "balanced": return i18n("BALANCED")
    case "performance": return i18n("PERFORMANCE")
    default: return String(id).replace(/-/g, " ").toUpperCase()
    }
}

// Sentence-case name for a screen reader.
function name(id, i18n) {
    switch (id) {
    case "power-saver": return i18n("Power saver")
    case "balanced": return i18n("Balanced")
    case "performance": return i18n("Performance")
    default: return String(id).replace(/-/g, " ")
    }
}

// Plasma reports the holds as a list of { Name, Icon, Profile, Reason }.
function holdsList(holds) {
    if (!holds)
        return []
    if (Array.isArray(holds))
        return holds
    if (typeof holds.length === "number")
        return Array.prototype.slice.call(holds)
    return Object.keys(holds).length > 0 ? [holds] : []
}

function activeHolds(holds, active) {
    return holdsList(holds).filter(function (h) { return h && h.Profile === active })
}

// The next profile in Plasma's order, wrapping. Performance is skipped while the daemon says it is not
// available. Returns "" when there is nowhere to go.
function next(profiles, active, performanceInhibited) {
    var list = []
    for (var i = 0; i < profiles.length; i++)
        if (!(performanceInhibited && profiles[i] === "performance"))
            list.push(profiles[i])
    if (list.length === 0)
        return ""
    var at = profiles.indexOf(active)
    for (var step = 1; step <= profiles.length; step++) {
        var candidate = profiles[(at + step + profiles.length) % profiles.length]
        if (list.indexOf(candidate) !== -1)
            return candidate === active ? "" : candidate
    }
    return ""
}

function available(installed, profiles) {
    return !!installed && profiles.length > 0
}

// What the tooltip and a screen reader say when something needs saying; "" when all is normal. First match wins.
function notice(installed, profiles, errorShown, holds, active, inhibition, degradation, i18n) {
    if (!available(installed, profiles))
        return i18n("Power modes not available here")
    if (errorShown)
        return i18n("Couldn't change the power mode")
    var held = activeHolds(holds, active)
    if (held.length > 0) {
        var who = held[0].Name || held[0].ApplicationId || ""
        return who ? i18n("Held by %1", who) : i18n("Held by an app")
    }
    if (inhibition)
        return i18n("Performance not available")
    if (active === "performance" && degradation) {
        if (degradation === "lap-detected")
            return i18n("Performance limited: laptop on your lap")
        if (degradation === "high-operating-temperature")
            return i18n("Performance limited: running hot")
        return i18n("Performance limited")
    }
    return ""
}

function accessible(installed, profiles, active, upcoming, i18n) {
    if (!available(installed, profiles))
        return i18n("Power modes not available here")
    if (upcoming === "")
        return i18n("Power mode: %1", name(active, i18n))
    return i18n("Power mode: %1. Activate to switch to %2", name(active, i18n), name(upcoming, i18n))
}

// Short word under the columns, as on the wall.
function short(id, i18n) {
    switch (id) {
    case "power-saver": return i18n("SAVER")
    case "balanced": return i18n("BALANCED")
    case "performance": return i18n("PERFORMANCE")
    default: return String(id).replace(/-/g, " ").toUpperCase()
    }
}

// The foot: the active mode, or in one short line (11 characters fit) what is in its way. `notice` has the sentence.
function foot(installed, profiles, errorShown, holds, active, degradation, i18n) {
    if (!available(installed, profiles))
        return i18n("NO MODES")
    if (errorShown)
        return i18n("NOT CHANGED")
    if (activeHolds(holds, active).length > 0)
        return i18n("HELD BY APP")
    if (active === "performance" && degradation)
        return i18n("LIMITED")
    return short(active, i18n)
}

var ROWS = { "power-saver": 3, "balanced": 5, "performance": 7 }

// The columns to draw, in the daemon's profile order: only profiles the daemon reports, a profile it has no
// height for is left out, and performance is hidden while the daemon says it is not available (unless it is
// the active one, which must stay visible).
function columns(profiles, active, performanceInhibited, i18n) {
    var out = []
    for (var i = 0; i < profiles.length; i++) {
        var id = profiles[i]
        if (ROWS[id] === undefined)
            continue
        if (id === "performance" && performanceInhibited && active !== "performance")
            continue
        out.push({ id: id, rows: ROWS[id], name: name(id, i18n) })
    }
    out.sort(function (a, b) { return a.rows - b.rows })
    return out
}
