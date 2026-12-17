.pragma library
// Sizes, colours and fonts of the Dot widgets. Values come from the approved widget wall.

var tile = 118
var radius = 26
var pillHeight = 52
var circleButton = 52
var padding = 14
var gap = 14
var captionSize = 10.5
var dotMid = 26
var dotBig = 44

var numberFont = "Nizho Dot"
var textFont = "Geist"
var monoFont = "Geist Mono"

// kind: "w" white/charcoal, "k" black/off-white, "c" cobalt.
function colours(kind, dark) {
    if (kind === "k")
        return dark ? { bg: "#f2f2f0", fg: "#111111" } : { bg: "#141414", fg: "#f2f2f0" }
    if (kind === "c")
        return dark ? { bg: "#3D5AFE", fg: "#ffffff" } : { bg: "#1F3FD1", fg: "#ffffff" }
    return dark ? { bg: "#1c1c1c", fg: "#f2f2f0" } : { bg: "#ffffff", fg: "#111111" }
}

// Cobalt for small accents (second hand, chart dots) on a tile of the given kind. It must read on that tile:
// the light cobalt on dark tiles (w in Dark, k in Light), the deep cobalt on light tiles (w in Light, k in Dark).
// A cobalt tile (c) never takes a mark; it gets its own text colour.
function mark(kind, dark) {
    if (kind === "c")
        return colours("c", dark).fg
    var tileIsDark = (kind === "k") ? !dark : dark
    return tileIsDark ? "#5B7CFF" : "#1F3FD1"
}

// Size of a widget frame that spans cols x rows tiles, with the wall's gap between them.
function frameSize(cols, rows) {
    return { w: cols * tile + (cols - 1) * gap, h: rows * tile + (rows - 1) * gap }
}
