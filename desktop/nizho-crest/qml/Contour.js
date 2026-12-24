.pragma library
// Crest contour maths. Pure functions, no colours, no look constants: everything comes in `look`
// (see looks/<name>/Look.qml `geo`). Window coordinates: origin top-left, y grows down, y = 0 is
// the bar's lower edge. Straight runs lie on whole device pixels (see shape()).
// look: { tabHalfW, tideDepth, tideShoulder, tideCorner, openHalfW, openDepth, openShoulder,
//         openCorner, hillMax }

function mix(a, b, t) { return a + (b - a) * t }
function bell(d) { d = Math.abs(d); if (d >= 1) return 0; var t = 1 - d; return t * t * t * (t * (t * 6 - 15) + 10) }
function snap(v, dpr) { return Math.round(v * dpr) / dpr }

function bez(out, x0, y0, x1, y1, x2, y2, x3, y3, n) {
    for (var i = 1; i <= n; i++) {
        var t = i / n, u = 1 - t
        out.push({ x: u*u*u*x0 + 3*u*u*t*x1 + 3*u*t*t*x2 + t*t*t*x3,
                   y: u*u*u*y0 + 3*u*u*t*y1 + 3*u*t*t*y2 + t*t*t*y3 })
    }
}
function quad(out, x0, y0, x1, y1, x2, y2, n) {
    for (var i = 1; i <= n; i++) {
        var t = i / n, u = 1 - t
        out.push({ x: u*u*x0 + 2*u*t*x1 + t*t*x2, y: u*u*y0 + 2*u*t*y1 + t*t*y2 })
    }
}
function snapAll(out, dpr) {
    for (var j = 0; j < out.length; j++) { out[j].x = snap(out[j].x, dpr); out[j].y = snap(out[j].y, dpr) }
}

// Tide tab: the bar edge swells into a tab of half-width halfW and depth d with S-shoulders of
// width sh (crest-motion make.py wave_path). d <= 0 gives no points (flat bar edge).
function tide(halfW, d, sh, dpr, cx, raw) {
    var out = []
    if (d <= 0.01) return { points: out, bottom: 0 }
    var xl = cx - halfW, xr = cx + halfW
    var r = Math.min(12, d / 2)
    out.push({ x: xr + sh, y: 0 })
    bez(out, xr + sh, 0, xr + sh * 0.45, 0, xr, d * 0.15, xr, d * 0.5, 12)
    out.push({ x: xr, y: d - r })
    quad(out, xr, d - r, xr, d, xr - r, d, 8)
    out.push({ x: xl + r, y: d })
    quad(out, xl + r, d, xl, d, xl, d - r, 8)
    out.push({ x: xl, y: d * 0.5 })
    bez(out, xl, d * 0.5, xl, d * 0.15, xl - sh * 0.45, 0, xl - sh, 0, 12)
    if (!raw) snapAll(out, dpr)
    return { points: out, bottom: snap(d, dpr) }
}

var CORNER_N = 12, FLAT_N = 4, HILL_N = 28

// One shape for the whole morph. p = 0 is the tide tab (the same curve as tide(): tabHalfW wide,
// depth d), p = 1 is the open panel (openHalfW wide, depth d = openDepth, hill on the lower edge).
// The point count is the same for every p and d, so the outline can be interpolated and never
// jumps.
// Whole device pixels: the walls (xl, xr), the shoulder feet and the depth d are snapped to 1/dpr,
// so every straight run (walls, flat lower edge) lies on the pixel grid. The points on the curves
// (shoulders, corners, hill) are computed from those snapped values and are NOT snapped one by
// one: snapping each point bends a smooth curve into visible steps and straight facets.
// The lower edge has FLAT_N points on its straight part and HILL_N on the hill (about 3 px apart).
// The hill is added to the whole lower edge, both corners included: corner and hill are then one
// curve, wherever the hill is. (With the corner ending level and the hill starting inside it, the
// first tab showed a bump.) `at` is the hill's centre in the open panel, in px from the left wall
// (the icon of the active tab); default: the first tab.
// raw = true skips the snap (the tests measure the geometry gap on its own).
function shape(look, p, d, dpr, cx, raw, at) {
    p = Math.max(0, Math.min(1, p)); d = Math.max(0, d)
    var s = function (v) { return raw ? v : snap(v, dpr) }
    var halfW = mix(look.tabHalfW, look.openHalfW, p)
    var sh = mix(look.tideShoulder, look.openShoulder, p)
    var xl = s(cx - halfW), xr = s(cx + halfW)
    var fl = s(cx - halfW - sh), fr = s(cx + halfW + sh)
    d = s(d)
    var r = Math.min(mix(look.tideCorner, look.openCorner, p), d / 2)
    var f = 14
    var sy = Math.max(0, Math.min(mix(d * 0.5, f, p), d - r))
    var cy = mix(d * 0.15, f * 0.38, p)
    var hd = Math.min(1, d / 32) * look.hillMax * p
    var hx = xl + mix(22, at === undefined ? 44 : at, p), hw = mix(36, 52, p)
    var hill = function (x) { return hd * bell(Math.max(0, Math.abs(x - hx) - 3) / hw) }
    // the straight parts left and right of the hill end here; a part with no length gives its
    // points to the hill, so the count never changes and no two points fall together
    var right = xr - r, left = xl + r
    var h0 = Math.max(left, Math.min(right, hx + hw + 3))
    var h1 = Math.max(left, Math.min(right, hx - hw - 3))
    var nr = right - h0 > 0.01 ? FLAT_N : 0, nl = h1 - left > 0.01 ? FLAT_N : 0
    var nh = HILL_N + 2 * FLAT_N - nr - nl
    var out = []
    var lower = function (from, to, n) {
        for (var i = 1; i <= n; i++) {
            var x = from + (to - from) * i / n
            out.push({ x: x, y: d + hill(x) })
        }
    }
    var corner = function (x0, y0, x1, y1, x2, y2) {
        var first = out.length
        quad(out, x0, y0, x1, y1, x2, y2, CORNER_N)
        for (var i = first; i < out.length; i++) out[i].y += hill(out[i].x)
    }
    out.push({ x: fr, y: 0 })
    bez(out, fr, 0, xr + (fr - xr) * 0.45, 0, xr, cy, xr, sy, 12)
    out.push({ x: xr, y: d - r + hill(xr) })
    corner(xr, d - r, xr, d, right, d)
    lower(right, nr ? h0 : right, nr)
    lower(nr ? h0 : right, nl ? h1 : left, nh)
    lower(h1, left, nl)
    corner(left, d, xl, d, xl, d - r)
    out.push({ x: xl, y: sy })
    bez(out, xl, sy, xl, cy, xl - (xl - fl) * 0.45, 0, fl, 0, 12)
    var maxY = 0
    for (var j = 0; j < out.length; j++) if (out[j].y > maxY) maxY = out[j].y
    return { points: out, bottom: maxY }
}

// The path of a stroke `w` wide that lies wholly inside the outline: every point moved w / 2 along
// the inward normal (the outline runs from the right shoulder foot down the right wall, along the
// lower edge to the left and up the left wall, so inward is (-dy, dx)). With w = one device pixel
// the stroke then covers exactly one pixel row or column on every straight run, instead of half a
// pixel on each side of it.
function inset(pts, w) {
    var out = [], n = pts.length, h = w / 2
    var unit = function (a, b) {
        var dx = b.x - a.x, dy = b.y - a.y, l = Math.sqrt(dx * dx + dy * dy)
        return l > 1e-9 ? { x: -dy / l, y: dx / l } : null
    }
    for (var i = 0; i < n; i++) {
        var n1 = i > 0 ? unit(pts[i - 1], pts[i]) : null
        var n2 = i < n - 1 ? unit(pts[i], pts[i + 1]) : null
        if (!n1) n1 = n2
        if (!n2) n2 = n1
        if (!n1) { out.push({ x: pts[i].x, y: pts[i].y }); continue }
        // the mitre point: h away from both neighbouring segments, so a straight run stays exactly parallel
        var k = h / Math.max(0.5, 1 + n1.x * n2.x + n1.y * n2.y)
        out.push({ x: pts[i].x + (n1.x + n2.x) * k, y: pts[i].y + (n1.y + n2.y) * k })
    }
    return out
}

function gcd(a, b) { while (b) { var t = a % b; a = b; b = t } return a }
// The window sizes of bounds(), grown so that width and height are a whole number of device
// pixels at this scale. A size that is not (369 px at 150 % = 553.5) makes the compositor stretch
// the picture by a fraction of a pixel, which smears the outline. Sizes are always a multiple of
// 4 logical px, which is whole at 100, 125, 150, 175 and 200 %, so the common scales share one
// size; any other scale (in 120ths, as Wayland sends it) gets the multiple it needs.
function fit(b, dpr) {
    var n = Math.round(dpr * 120)
    var step = 120 / gcd(n, 120)
    step = step * 4 / gcd(step, 4)
    var up = function (v) { return Math.ceil(v / step) * step }
    return { compact: { w: up(b.compact.w), h: up(b.compact.h) }, open: { w: up(b.open.w), h: up(b.open.h) } }
}

// Window sizes in logical px. compact = the tide tab incl. shoulders (368x34 for the Nizho look);
// open = the open panel incl. shoulders and the hill.
function bounds(look) {
    return {
        compact: { w: 2 * (look.tabHalfW + look.tideShoulder), h: Math.ceil(look.tideDepth) + 2 },
        open: { w: 2 * (look.openHalfW + look.openShoulder), h: Math.ceil(look.openDepth + look.hillMax) + 2 }
    }
}
