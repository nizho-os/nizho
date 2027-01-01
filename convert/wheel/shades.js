// Shades of the accent the person chose, readable on the surface they are drawn on. The format wheel and the edit
// window each have a copy: keep them the same (scripts/test-qml-accent-copies.py checks that).
.pragma library
.import "accent.js" as A

function parts(colour) { return [colour.r, colour.g, colour.b].map(function (v) { return Math.round(v * 255) }) }

// Nizho's own green keeps the shades it was drawn with.
function isOurs(colour) { return A.hex(parts(colour)) === A.FALLBACK }

// WCAG contrast of two colours, 1 to 21.
function contrast(one, two) {
    var a = A.luminance(parts(one)) + 0.05, b = A.luminance(parts(two)) + 0.05
    return Math.max(a, b) / Math.min(a, b)
}

// `share` (0 to 1) of one colour in the other.
function mix(one, other, share) {
    var a = parts(one), b = parts(other)
    return Qt.color(A.hex(a.map(function (v, i) { return b[i] + (v - b[i]) * share })))
}

// The colour itself, or as much lighter (or darker) as it needs to stand out `ratio`:1 on every one of the surfaces.
function on(surfaces, colour, ratio, lighter) {
    var end = Qt.color(lighter ? "#ffffff" : "#000000")
    for (var share = 0; share < 1; share += 0.02) {
        var shade = mix(end, colour, share)
        if (surfaces.every(function (s) { return contrast(shade, s) >= ratio })) return shade
    }
    return end
}

// A patch of the accent on this surface: the accent as chosen, unless it could hardly be told from it (white on white).
function patch(surface, colour, lighter) {
    return contrast(colour, surface) < 1.2 ? on([surface], colour, 3, lighter) : colour
}

// Words on a patch of this colour: near-black or white, black where neither reaches 4.5:1.
function ink(colour) {
    var dark = Qt.color("#07080e"), light = Qt.color("#ffffff")
    if (contrast(dark, colour) >= 4.5) return dark
    return contrast(light, colour) >= 4.5 ? light : Qt.color("#000000")
}
