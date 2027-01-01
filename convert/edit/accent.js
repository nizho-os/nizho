// Nizho accent maths, shared by the Plasma pieces. Copies of this file must stay byte-identical
// (scripts/test-qml-accent-copies.py checks that and unit-tests these functions).
.pragma library

var FALLBACK = "#4db491"
var GREEN_TEXT = "#1f7a5c"

function parse(s) {
    var m = /^\s*(\d{1,3})\s*,\s*(\d{1,3})\s*,\s*(\d{1,3})\s*(?:,\s*\d{1,3}\s*)?$/.exec(String(s))
    if (!m) return null
    var c = [Number(m[1]), Number(m[2]), Number(m[3])]
    for (var i = 0; i < 3; i++) if (c[i] > 255) return null
    return c
}

function hex(c) {
    var h = ""
    for (var i = 0; i < 3; i++) {
        var v = Math.max(0, Math.min(255, Math.round(c[i]))).toString(16)
        h += (v.length < 2 ? "0" : "") + v
    }
    return "#" + h
}

function luminance(c) {
    var l = 0, w = [0.2126, 0.7152, 0.0722]
    for (var i = 0; i < 3; i++) {
        var v = c[i] / 255
        l += w[i] * (v <= 0.03928 ? v / 12.92 : Math.pow((v + 0.055) / 1.055, 2.4))
    }
    return l
}

// WCAG contrast of colour c on white.
function contrastOnWhite(c) { return 1.05 / (luminance(c) + 0.05) }

function accentOf(s) {
    var c = parse(s)
    return c ? hex(c) : FALLBACK
}

// Darker text role for light looks: the green default maps to GREEN_TEXT; any other colour is
// darkened until it reaches 4.5:1 on white.
function accentTextOf(s) {
    var c = parse(s)
    if (!c) return GREEN_TEXT
    if (c[0] === 77 && c[1] === 180 && c[2] === 145) return GREEN_TEXT
    var n = 0
    while (contrastOnWhite(c) < 4.5 && n < 200) {
        c = [c[0] * 0.95, c[1] * 0.95, c[2] * 0.95]
        n++
    }
    return hex(c)
}
