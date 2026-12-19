.pragma library
// Crest contour maths. Pure functions, no colours, no look constants: everything comes in `look`
// (see looks/<name>/Look.qml `geo`). Window coordinates: origin top-left, y grows down, y = 0 is
// the bar's lower edge. Every point is snapped to 1/dpr (whole device pixels).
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

var BOTTOM_N = 32

// One shape for the whole morph. p = 0 is the tide tab (the same curve as tide(): tabHalfW wide,
// depth d), p = 1 is the open panel (openHalfW wide, depth d = openDepth, hill on the lower edge).
// The point count is the same for every p and d, so the outline can be interpolated and never
// jumps. raw = true skips the snap (the tests measure the geometry gap on its own).
function shape(look, p, d, dpr, cx, raw) {
    p = Math.max(0, Math.min(1, p)); d = Math.max(0, d)
    var halfW = mix(look.tabHalfW, look.openHalfW, p)
    var sh = mix(look.tideShoulder, look.openShoulder, p)
    var r = Math.min(mix(look.tideCorner, look.openCorner, p), d / 2)
    var xl = cx - halfW, xr = cx + halfW
    var f = 14
    var sy = Math.max(0, Math.min(mix(d * 0.5, f, p), d - r))
    var cy = mix(d * 0.15, f * 0.38, p)
    var hd = Math.min(1, d / 32) * look.hillMax * p
    var hx = xl + mix(22, 44, p), hw = mix(36, 52, p)
    var hill = function (x) { return hd * bell(Math.max(0, Math.abs(x - hx) - 3) / hw) }
    var dL = d + hill(xl + r), dR = d + hill(xr - r)
    var out = []
    out.push({ x: xr + sh, y: 0 })
    bez(out, xr + sh, 0, xr + sh * 0.45, 0, xr, cy, xr, sy, 12)
    out.push({ x: xr, y: dR - r })
    quad(out, xr, dR - r, xr, dR, xr - r, dR, 8)
    for (var i = 1; i <= BOTTOM_N; i++) {
        var x = (xr - r) + ((xl + r) - (xr - r)) * i / BOTTOM_N
        out.push({ x: x, y: d + hill(x) })
    }
    quad(out, xl + r, dL, xl, dL, xl, dL - r, 8)
    out.push({ x: xl, y: sy })
    bez(out, xl, sy, xl, cy, xl - sh * 0.45, 0, xl - sh, 0, 12)
    if (!raw) snapAll(out, dpr)
    var maxY = 0
    for (var j = 0; j < out.length; j++) if (out[j].y > maxY) maxY = out[j].y
    return { points: out, bottom: maxY }
}

// Window sizes in logical px. compact = the tide tab incl. shoulders (368x34 for the Nizho look);
// open = the open panel incl. shoulders and the hill.
function bounds(look) {
    return {
        compact: { w: 2 * (look.tabHalfW + look.tideShoulder), h: Math.ceil(look.tideDepth) + 2 },
        open: { w: 2 * (look.openHalfW + look.openShoulder), h: Math.ceil(look.openDepth + look.hillMax) + 2 }
    }
}
