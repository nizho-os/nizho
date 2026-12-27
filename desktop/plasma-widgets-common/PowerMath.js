.pragma library
// The choice of power modes and what needs saying about them, shared by both widget looks. Pure functions,
// testable without Plasma. `i18n` is Plasma's translation function; tests pass a stand-in.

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

// The line that says what is out of the ordinary; "" when all is normal. First match wins.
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
