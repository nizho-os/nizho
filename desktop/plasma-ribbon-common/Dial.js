.pragma library
// The analog clock face and hands as one SVG, with the geometry of the approved stills. d is the dial's width
// in pixels; minute ticks are drawn only on the large dial. t: the card's colour tokens.

function svg(d, hours, minutes, t) {
    var c = d / 2
    var out = "<svg xmlns='http://www.w3.org/2000/svg' width='" + d + "' height='" + d + "' viewBox='0 0 " + d + " " + d + "'>"
    function line(x1, y1, x2, y2, colour, width, round) {
        out += "<line x1='" + x1.toFixed(2) + "' y1='" + y1.toFixed(2) + "' x2='" + x2.toFixed(2) + "' y2='" + y2.toFixed(2)
             + "' stroke='" + colour + "' stroke-width='" + width + "'" + (round ? " stroke-linecap='round'" : "") + "/>"
    }
    for (var i = 0; i < 60; i++) {
        var major = i % 15 === 0, hour = i % 5 === 0
        if (!hour && d < 200)
            continue
        var a = i * 6 * Math.PI / 180
        var r1 = c - 4, r0 = r1 - (hour ? (major ? d * 0.085 : d * 0.05) : d * 0.025)
        line(c + r0 * Math.sin(a), c - r0 * Math.cos(a), c + r1 * Math.sin(a), c - r1 * Math.cos(a),
             hour ? t.hi : t.lo, hour ? (major ? 4 : 2) : 1, false)
    }
    var hands = [[((hours % 12) + minutes / 60) * 30, d * 0.26, Math.max(4, Math.round(d / 32))],
                 [minutes * 6, d * 0.40, Math.max(3, Math.round(d / 48))]]
    for (var h = 0; h < hands.length; h++) {
        var ang = hands[h][0] * Math.PI / 180, len = hands[h][1]
        line(c - 6 * Math.sin(ang), c + 6 * Math.cos(ang), c + len * Math.sin(ang), c - len * Math.cos(ang),
             t.hi, hands[h][2], true)
    }
    var r = Math.max(4, Math.round(d / 26))
    out += "<circle cx='" + c + "' cy='" + c + "' r='" + (r + 2) + "' fill='" + t.hi + "'/>"
    out += "<circle cx='" + c + "' cy='" + c + "' r='" + (r - 1) + "' fill='" + t.mark + "'/></svg>"
    return out
}

// The timer's ring: a 128 px circle, the part still to run in the accent, clockwise from 12 o'clock.
function ring(frac, t) {
    var r = 60, round = 2 * Math.PI * r, part = Math.max(0, Math.min(1, frac)) * round
    var out = "<svg xmlns='http://www.w3.org/2000/svg' width='128' height='128' viewBox='0 0 128 128'>"
            + "<circle cx='64' cy='64' r='60' fill='none' stroke='" + t.track + "' stroke-width='8'/>"
    if (part > 0)
        out += "<circle cx='64' cy='64' r='60' fill='none' stroke='" + t.mark + "' stroke-width='8' stroke-linecap='round'"
             + " stroke-dasharray='" + part.toFixed(2) + " " + round.toFixed(2) + "' transform='rotate(-90 64 64)'/>"
    return out + "</svg>"
}

// The corners outside a rounded square, in the card's colour: laid over a picture it rounds the picture.
function corners(size, radius, colour) {
    var s = size, r = radius
    return "<svg xmlns='http://www.w3.org/2000/svg' width='" + s + "' height='" + s + "' viewBox='0 0 " + s + " " + s + "'>"
         + "<path fill='" + colour + "' d='M0 0H" + r + "A" + r + " " + r + " 0 0 0 0 " + r + "Z"
         + "M" + s + " 0V" + r + "A" + r + " " + r + " 0 0 0 " + (s - r) + " 0Z"
         + "M" + s + " " + s + "H" + (s - r) + "A" + r + " " + r + " 0 0 0 " + s + " " + (s - r) + "Z"
         + "M0 " + s + "V" + (s - r) + "A" + r + " " + r + " 0 0 0 " + r + " " + s + "Z'/></svg>"
}
