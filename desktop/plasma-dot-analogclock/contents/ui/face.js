.pragma library
// The analog clock face of the approved still (design-sources/dot-theme/pixel-v3/analog-e2.py, option E refined),
// as dots for DotCells. The face is a square of S logical px (152 on a 1x1 tile, 360 on a 2x2); every size is the
// 152 px design scaled by k = S / 152. Dots are {x, y, d, c} with the centre and diameter in logical px and c a
// colour token: "fg" the hands and the 12/3/6/9 marks, "sub" the other hour marks, "tick" the minute marks.
// Pure so it can be tested without Plasma. There is no second hand.

function point(c, deg, r) {
    var a = deg * Math.PI / 180
    return { x: c + r * Math.sin(a), y: c - r * Math.cos(a) }
}

// Radius rounded to half a pixel, as the still does; the dot's diameter is twice that.
function diameter(r) { return Math.round(r * 2) / 2 * 2 }

// Beaded hand: dots from the centre outwards, each one smaller, 1 k apart, until the next would pass `length`.
function hand(out, c, k, deg, length, r0, r1) {
    var d = 0, r = r0
    while (d + r <= length) {
        var p = point(c, deg, d)
        out.push({ x: p.x, y: p.y, d: diameter(r), c: "fg" })
        d += 2 * r + 1 * k
        r = r0 + (r1 - r0) * (d / length)
    }
}

// Draw order matters: marks first, then the minute hand, then the hour hand on top.
function dots(S, hours, minutes) {
    var c = S / 2, k = S / 152, out = []
    for (var i = 0; i < 60; i++) {
        var p = point(c, i * 6, 70 * k)
        if (i % 15 === 0)
            out.push({ x: p.x, y: p.y, d: diameter(4 * k), c: "fg" })
        else if (i % 5 === 0)
            out.push({ x: p.x, y: p.y, d: diameter(3 * k), c: "sub" })
        else
            out.push({ x: p.x, y: p.y, d: diameter(1.5 * k), c: "tick" })
    }
    var ha = (hours % 12 + minutes / 60) * 30, ma = minutes * 6
    hand(out, c, k, ma, 68 * k, 4.5 * k, 2 * k)    // minute: long and slim, the tip on the minute ring
    hand(out, c, k, ha, 50 * k, 6.5 * k, 4.5 * k)  // hour: short and heavy, stops short of the hour marks
    return out
}
