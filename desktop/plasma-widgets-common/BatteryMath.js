.pragma library
// Battery arithmetic shared by both widget looks. Pure functions, testable without Plasma.

// UPower's default "low" level (PercentageLow in UPower.conf).
var lowPercent = 20

function parts(remainingMsec) {
    var minutes = Math.floor(remainingMsec / 60000)
    return { hours: Math.floor(minutes / 60), minutes: minutes % 60, total: minutes }
}

function keptAtThreshold(pluggedIn, threshold, percent) {
    return pluggedIn && threshold > 0 && threshold < 100 && percent >= threshold - 1
}

// Low enough to mark: only while running on the battery.
function isLow(hasInternal, state, percent) {
    return hasInternal && state === "discharging" && percent <= lowPercent
}

// The batteries of other devices (mouse, headphones): the rows of Plasma's battery model that do not power
// the computer. `rows` is a list of { PrettyName, Percent, IsPowerSupply }.
function peripherals(rows) {
    var out = []
    for (var i = 0; i < rows.length; i++)
        if (rows[i] && !rows[i].IsPowerSupply)
            out.push({ name: String(rows[i].PrettyName), percent: rows[i].Percent })
    return out
}
