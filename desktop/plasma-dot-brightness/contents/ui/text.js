.pragma library
// Screen brightness for the Dot brightness tile: which display, the percentage, the dots and the next value.
// Pure functions so they can be tested without Plasma. A display is {name, label, isInternal, brightness, max}
// exactly as the display model reports it (brightness and max in the display's own units). `i18n` is Plasma's
// translation function; tests pass a stand-in. No value is invented here: no display, no number.

var dots = 24
// One arrow key, one wheel notch.
var stepPercent = 4

// The display the tile controls: the built-in one when the model lists one, else the first display it lists,
// else null. A display with no usable range is skipped, so the tile never offers a control that cannot act.
function usable(d) {
    return !!d && typeof d.name === "string" && d.name !== "" && d.max > 0 && d.brightness >= 0
}

function pick(displays) {
    var first = null
    for (var i = 0; i < displays.length; i++) {
        if (!usable(displays[i]))
            continue
        if (displays[i].isInternal === true)
            return displays[i]
        if (first === null)
            first = displays[i]
    }
    return first
}

// True when the tile can change the brightness: Plasma says it can and a display with a range exists.
function adjustable(available, display) {
    return available === true && display !== null && display !== undefined
}

function percent(d) {
    return Math.max(0, Math.min(100, Math.round(100 * d.brightness / d.max)))
}

// Lit dots out of `count` for a percentage.
function lit(pct, count) {
    return Math.max(0, Math.min(count, Math.round(count * pct / 100)))
}

// The value to ask for: a whole number of the display's own units for a percentage. Never below one unit,
// so a key or a click cannot turn the backlight completely off and leave a dark screen with no way back.
function valueFor(d, pct) {
    var p = Math.max(0, Math.min(100, pct))
    return Math.max(1, Math.min(d.max, Math.round(d.max * p / 100)))
}

// One step up (direction 1) or down (-1) from what the display reports now, `steps` times.
function stepValue(d, direction, steps) {
    return valueFor(d, percent(d) + direction * stepPercent * (steps === undefined ? 1 : steps))
}

// Which dot a click at x (logical px from the bar's left edge) is on, 0..count-1; pitch is the dot pitch.
function dotAt(x, pitch, count) {
    return Math.max(0, Math.min(count - 1, Math.floor(x / pitch)))
}

// The value for a click on dot `index`: that dot and the ones before it lit.
function dotValue(d, index, count) {
    return valueFor(d, 100 * (index + 1) / count)
}

// The line under the bar: the percentage; when the display is not the built-in one, its name follows so the
// number is never taken for the laptop screen. Upper case is drawn by the label.
function foot(d, i18n) {
    var p = percent(d) + "%"
    if (d.isInternal === true || !d.label)
        return p
    return i18n("%1 · %2", p, d.label)
}

function unavailable(i18n) {
    return i18n("NOT ADJUSTABLE HERE")
}

// For a screen reader: the name is fixed; the level is the description, so a change is not a new name.
function name(d, i18n) {
    if (!d)
        return i18n("Display brightness, not adjustable here")
    return d.label ? i18n("Display brightness, %1", d.label) : i18n("Display brightness")
}

function description(d, i18n) {
    return d ? i18n("%1 percent", percent(d)) : ""
}
