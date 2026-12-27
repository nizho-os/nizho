.pragma library
// One damped spring step. `vel` keeps every spring's velocity under `key`, so a retarget in
// mid-flight keeps its velocity (an interrupt never snaps).
function spring(vel, key, value, target, k, ratio, dt) {
    vel[key] += (k * (target - value) - 2 * ratio * Math.sqrt(k) * vel[key]) * dt
    return value + vel[key] * dt
}
// The exact answer of a spring without overshoot (damping ratio 1), so an uneven pair of frames (0.5 ms, then
// 15 ms) ends at the same place and speed as two even ones. `seconds` is the look's duration: half of the way
// is done after 0.27 of it, 90 % after 0.62.
function calm(vel, key, value, target, seconds, dt) {
    var w = 2 * Math.PI / seconds, a = value - target, b = (vel[key] || 0) + w * a, e = Math.exp(-w * dt)
    vel[key] = (b - w * (a + b * dt)) * e
    return target + (a + b * dt) * e
}
// 0 up to a, 1 from b on, smooth between. Everything that shows or hides on the way is a ramp of a spring's
// value, never of a clock, so a move can turn round anywhere.
function ramp(v, a, b) { var t = Math.max(0, Math.min(1, (v - a) / (b - a))); return t * t * (3 - 2 * t) }

// ---- timed tweens (the "measure" timing kind) ----
// Curves map progress x (0..1) to eased progress (0..1).
function ease(curve, x) {
    if (x <= 0) return 0
    if (x >= 1) return 1
    if (curve === "decelerate") { var u = 1 - x; return 1 - u * u * u }   // fast start, soft landing
    if (curve === "accelerate") return x * x * x
    return x                                                              // "linear" and anything unknown
}
// One timed step. `st` keeps every tween's state under `key` ({ v, from, to, t, dur, span }), so it must be
// the same object on every call; an unseeded key starts at 0 (tweenSet seeds another value).
// A new `target` restarts from the current value `v`, so a reversal in mid-flight never jumps. The new segment
// takes `durMs` scaled by the distance it has left against the longest move seen (`span`): reversing at 10 %
// of the way takes 10 % of the time, not the full duration again.
// `t` is the elapsed time (ms) of the current segment, kept between calls; `dt` is in seconds.
function tween(st, key, target, durMs, curve, dt) {
    var s = st[key]
    if (!s) s = st[key] = { v: 0, from: 0, to: 0, t: 0, dur: durMs, span: 0 }
    if (s.to !== target) {
        s.from = s.v; s.to = target; s.t = 0
        var dist = Math.abs(target - s.v)
        if (dist > s.span) s.span = dist
        s.dur = s.span > 0 ? durMs * dist / s.span : durMs
    }
    s.t += dt * 1000
    var x = s.dur > 0 ? Math.min(1, s.t / s.dur) : 1
    s.v = x >= 1 ? target : s.from + (target - s.from) * ease(curve, x)
    return s.v
}
// Put a tween at rest on `value` (after the caller set the value directly). The longest move seen is kept.
function tweenSet(st, key, value) { st[key] = { v: value, from: value, to: value, t: 0, dur: 0, span: st[key] ? st[key].span || 0 : 0 } }
// True once the current segment has reached its target.
function tweenDone(st, key, durMs) {
    var s = st[key]
    return !s || s.v === s.to && (s.t >= (s.dur !== undefined ? s.dur : durMs) || s.from === s.to)
}

// Durations of the "measure" kind. A look gives either swellMs/openMs/closeMs (+ curve), or the two
// phases lineMs + dropMs (the Caliper look): then td and p run on ONE linear clock of lineMs+dropMs
// and the look splits that clock into the line phase and the drop phase (with the decelerate ease on
// each). One clock means a reversal in mid-flight retraces both phases and never jumps.
// which: "swell" | "open" | "close".
function measureMs(tm, which) {
    var v = tm[which + "Ms"]
    if (v !== undefined) return v
    return (tm.lineMs || 0) + (tm.dropMs || 0)
}
function measureCurve(tm) {
    if (tm.curve !== undefined) return tm.curve
    return tm.lineMs !== undefined ? "linear" : "decelerate"
}
