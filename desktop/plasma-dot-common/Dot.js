.pragma library
// Sizes, colours and fonts of the Dot widgets. Values come from the approved widget wall.

var tile = 192
var radius = 26
var pillHeight = 52
var circleButton = 52
var padding = 20
var gap = 16
var captionSize = 22
// Rows of a 192 px tile, from the wall: caption, number, foot (top of each box). Pass them through snap().
var capY = 20
var numY = 58
var footY = 158

// Rows of a tile whose number is numH tall, as the wall lays them out (wall3.css: the number area is flex:1 between
// the caption and the foot, 152 px inside). A number of 76 or more starts at numY and pushes the foot down
// (84 -> foot 158); a shorter one is centred in the 76 px band above a foot that stays at 150.
function cardRows(numH, dpr) {
    if (numH >= 76)
        return { numY: snap(numY, dpr), footY: snap(numY + numH + gap, dpr) }
    return { numY: snap(numY + (76 - numH) / 2, dpr), footY: snap(150, dpr) }
}

var numberFont = "Nizho Dot"
var textFont = "Geist"
var labelFont = "Departure Mono"

// A logical position moved to the nearest whole device pixel, in logical pixels.
function snap(v, dpr) { return Math.round(v * dpr) / dpr }

// A glyph cell of `cell` logical pixels, rounded to whole device pixels (at least one), in logical pixels.
function cellPx(cell, dpr) { return Math.max(1, Math.round(cell * dpr)) / dpr }
var monoFont = "Geist Mono"

// kind: "w" tile, "inv" inverted tile, "acc" signal orange. Values are measured from the wall render
// (wall3-orange.png, light only: there is no dark still, so the dark values are the same rule on the dark
// tiles). sub is the caption/secondary colour, dim the unlit parts (off dots, track). Both are SOLID: the wall's
// translucent colours blended over their tile, so no token has alpha and text never changes with what is behind.
function colours(kind, dark) {
    if (kind === "inv")
        return dark ? { bg: "#F2F2F0", fg: "#0A0A0A", sub: "#555555", dim: "#CFCFCD" }
                    : { bg: "#0A0A0A", fg: "#F2F2F0", sub: "#A8A8A8", dim: "#383838" }
    if (kind === "acc")
        return { bg: "#F05A24", fg: "#0A0A0A", sub: "#612813", dim: "#C24A1F" }
    return dark ? { bg: "#161616", fg: "#F2F2F0", sub: "#9C9C9C", dim: "#363636" }
                : { bg: "#FFFFFF", fg: "#0A0A0A", sub: "#5C5C5C", dim: "#DFDFDF" }
}

// The mark: the one colour of the Dot style (the running timer's tile, focus rings, the dock's open-app dots).
// fill is the tile colour, on the text on it (ink), dim its unlit dots; light and dark are the SMALL marks (rings,
// bars, dots) in the light and dark look: in the light look they are the same hue, darker, because the fill is 2.35:1
// on a selected row. "orange" is signal orange (the default), "green" Nizho green.
var marks = {
    orange: { name: "orange", fill: "#F05A24", on: "#0A0A0A", dim: "#C24A1F", light: "#C2410C", dark: "#F05A24" },
    green:  { name: "green",  fill: "#4DB491", on: "#0A0A0A", dim: "#409276", light: "#1F7A5C", dark: "#4DB491" }
}

// The mark for the desktop's highlight (accent) colour, a colour value or a string: Nizho green's fill is green, anything
// else is signal orange. A colour that is not ours never changes the look of a tile.
function accentTokens(highlight) {
    return String(highlight).toUpperCase() === "#4DB491" ? marks.green : marks.orange
}

// The icon of a control that is not available: faint on purpose (disabled controls are exempt from the 3:1 rule, but the
// icon is still visible); its meaning is also given in words (tooltip, screen reader).
function faint(dark) { return dark ? "#4D4D4D" : "#B3B3B3" }

// The small-mark colour in the light or dark look.
function markColour(tokens, dark) { return dark ? tokens.dark : tokens.light }

// Minute marks of the analog clock face: at least 3:1 on the white and the dark tile.
function tick(dark) { return dark ? "#6A6A6A" : "#949494" }

// Page colour behind the wall.
function page(dark) { return dark ? "#000000" : "#D6D6D0" }

// Small marks (second hand, chart dots) are the tile's plain text colour. The signal orange is kept for
// the acc tile and a running timer.
function mark(kind, dark) {
    return colours(kind, dark).fg
}

// Size of a widget frame that spans cols x rows tiles, with the wall's gap between them.
function frameSize(cols, rows) {
    return { w: cols * tile + (cols - 1) * gap, h: rows * tile + (rows - 1) * gap }
}
