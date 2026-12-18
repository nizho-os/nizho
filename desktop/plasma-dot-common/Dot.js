.pragma library
// Sizes, colours and fonts of the Dot widgets. Values come from the approved widget wall.

var tile = 192
var radius = 26
var pillHeight = 52
var circleButton = 52
var padding = 20
var gap = 16
var captionSize = 22
var dotMid = 26
var dotBig = 44

var numberFont = "Nizho Dot"
var textFont = "Geist"
var labelFont = "Departure Mono"

// Departure Mono is drawn on a 2x grid: 22 px is 11 cells of 2. At a screen scale that is not a whole
// number the size is rounded to whole device pixels: 11 * round(2 * dpr) device pixels, in logical pixels.
function labelPx(dpr) { return 11 * Math.round(2 * dpr) / dpr }

// A glyph cell of `cell` logical pixels, rounded to whole device pixels (at least one), in logical pixels.
function cellPx(cell, dpr) { return Math.max(1, Math.round(cell * dpr)) / dpr }
var monoFont = "Geist Mono"

// kind: "w" tile, "inv" inverted tile, "acc" signal orange. Values are the wall's (wall3.css).
// sub is the caption/secondary colour, dim the unlit parts (off dots, track).
function colours(kind, dark) {
    if (kind === "inv")
        return dark ? { bg: "#F2F2F0", fg: "#0A0A0A", sub: "#555555", dim: "#260A0A0A" }
                    : { bg: "#0A0A0A", fg: "#F2F2F0", sub: "#A8A8A8", dim: "#33F2F2F0" }
    if (kind === "acc")
        return { bg: "#F05A24", fg: "#0A0A0A", sub: "#9E0A0A0A", dim: "#330A0A0A" }
    return dark ? { bg: "#161616", fg: "#F2F2F0", sub: "#9C9C9C", dim: "#26F2F2F0" }
                : { bg: "#FFFFFF", fg: "#0A0A0A", sub: "#5C5C5C", dim: "#210A0A0A" }
}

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
