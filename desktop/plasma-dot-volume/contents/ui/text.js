.pragma library
// Volume for the Dot volume tile: the percentage, the dots, the words and the next level. Pure functions so they can
// be tested without Plasma. `volume` and `normal` are PulseAudio's own units (normal is 100 %); `sink` is the preferred
// output device or null. `i18n` is Plasma's translation function; tests pass a stand-in. No value is invented here:
// no output device, no number.

var dots = 10
// One arrow key, one wheel notch.
var stepPercent = 5
// PulseAudio can go to 150 % of normal; the tile shows it (the number fits three digits) but a step never raises
// the volume past 100 %.
var maxShown = 150

// A real output device: Plasma's placeholder "auto_null" (no sound card) is not one.
function present(sink) {
    return sink !== null && sink !== undefined && sink.name !== "auto_null"
}

function percent(volume, normal) {
    if (!(normal > 0) || !(volume >= 0))
        return 0
    return Math.max(0, Math.min(maxShown, Math.round(100 * volume / normal)))
}

// Lit dots out of `count`: the level up to 100 %, a dot per 10 %; muted shows none lit.
function lit(pct, muted, count) {
    if (muted)
        return 0
    return Math.max(0, Math.min(count, Math.round(Math.min(100, pct) * count / 100)))
}

// The number on the tile.
function number(hasSink, pct) {
    return hasSink ? String(pct) : "--"
}

function caption(hasSink, muted, i18n) {
    if (!hasSink)
        return i18n("NO OUTPUT")
    return muted ? i18n("MUTED") : i18n("VOLUME")
}

// The level after one key or wheel step from `pct` (direction 1 or -1), `steps` times. Up stops at 100 %, and from
// above 100 % up does nothing; down always works.
function stepTo(pct, direction, steps) {
    var n = steps === undefined ? 1 : steps
    if (direction > 0)
        return pct >= 100 ? pct : Math.min(100, pct + stepPercent * n)
    return Math.max(0, pct - stepPercent * n)
}

// The level for a click on dot `index`: that dot and the ones before it lit.
function dotPercent(index, count) {
    return Math.round(100 * (index + 1) / count)
}

function dotAt(x, pitch, count) {
    return Math.max(0, Math.min(count - 1, Math.floor(x / pitch)))
}

// The raw value to write for a percentage.
function raw(pct, normal) {
    return Math.round(normal * pct / 100)
}

// For a screen reader: a fixed name; the level is the description, so a change is not a new name.
function name(hasSink, i18n) {
    return hasSink ? i18n("Volume") : i18n("Volume, no output device")
}

function description(hasSink, muted, pct, i18n) {
    if (!hasSink)
        return ""
    return muted ? i18n("Muted, %1 percent", pct) : i18n("%1 percent", pct)
}
