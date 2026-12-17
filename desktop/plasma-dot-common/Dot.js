.pragma library
// Sizes, colours and fonts of the Dot widgets. Values come from the approved widget wall.

var tile = 118
var radius = 26
var pillHeight = 52
var circleButton = 52
var padding = 14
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

// Cobalt for small accents (second hand, chart dots) on the tiles.
function mark(dark) {
    return dark ? "#5B7CFF" : "#1F3FD1"
}
