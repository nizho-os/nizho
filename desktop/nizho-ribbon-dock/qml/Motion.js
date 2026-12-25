// All of the dock's motion is tuned here and nowhere else (the numbers come from docs/research/NIZHO-MOTION-SMOOTHNESS.md).
// A move is a damped spring driven by the real frame time; the velocity lives in the state, so a retarget in the middle of a
// move keeps it and an interrupt never snaps. With reduced motion a move is a 150 ms linear cross-fade instead.
.pragma library

// Presets, mass 1: stiffness k, damping c.
var QUICK = { k: 987, c: 62.8 };      // hover plates, press, marks, the dock re-centring (settles in about 240 ms)
var STANDARD = { k: 439, c: 41.9 };   // the dock's edge reveal and hide, popups (about 360 ms)
var GENTLE = { k: 224, c: 29.9 };     // large surfaces (about 500 ms)
var RELEASE = { k: 247, c: 27.6 };    // only after a flick with real momentum
var REDUCED_MS = 150;                 // the cross-fade that stands in for any move with reduced motion

var LABEL_DELAY_MS = 300;             // hover to the name label
var LABEL_GAP = 10;                   // label bottom to the dock's top, px at size 1.0
var SCROLL_MS = 200;                  // the app strip moving along when it overflows
var CROSSFADE_MS = 200;               // workspace cells (a cross-fade, not a spring)

var SUBSTEP = 0.002;                  // s: stiff springs stay stable at 30 ms frames when stepped in 2 ms pieces
var MAX_DT = 0.05;                    // s: a stalled frame never throws the spring

// One frame. `s` = { x, v } (kept by the caller), moves toward `target`. Returns true while it is still moving.
// `eps` is the rest distance (give a quarter device pixel for a position, 0.002 for a 0..1 fade).
function step(s, target, preset, dt, eps) {
    if (dt > MAX_DT) dt = MAX_DT
    var left = dt
    while (left > 1e-9) {
        var h = left < SUBSTEP ? left : SUBSTEP
        s.v += (-preset.k * (s.x - target) - preset.c * s.v) * h
        s.x += s.v * h
        left -= h
    }
    if (Math.abs(s.x - target) < eps && Math.abs(s.v) * 0.0167 < eps) { s.x = target; s.v = 0; return false }
    return true
}

// The reduced-motion twin: a linear move at 1/REDUCED_MS per ms of a 0..1 span.
function fade(s, target, dt, eps) {
    if (dt > MAX_DT) dt = MAX_DT
    var d = target - s.x, stp = dt * 1000 / REDUCED_MS
    s.v = 0
    if (Math.abs(d) <= stp || Math.abs(d) < eps) { s.x = target; return false }
    s.x += d > 0 ? stp : -stp
    return true
}
