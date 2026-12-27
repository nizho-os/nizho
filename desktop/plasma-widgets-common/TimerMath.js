.pragma library
// Timer arithmetic. Pure functions, testable without Plasma.

// "18:42", "0:00", "1:05:00". Part of a second still counts, so 0:00 means finished.
function text(ms) {
    var s = Math.max(0, Math.ceil(ms / 1000))
    var h = Math.floor(s / 3600), m = Math.floor(s % 3600 / 60), sec = s % 60
    var two = function (v) { return (v < 10 ? "0" : "") + v }
    return h > 0 ? h + ":" + two(m) + ":" + two(sec) : m + ":" + two(sec)
}

// A moment or a length kept as text: milliseconds, or NaN when it is damaged (no number, or more than a date can be).
function kept(text) {
    var ms = Number(text)
    return ms > 0 && ms <= 8.64e15 ? ms : NaN
}

// Time left until endMs. A clock set back never gives more than the whole length.
function left(endMs, nowMs, lengthMin) {
    return Math.max(0, Math.min(lengthMin * 60000, endMs - nowMs))
}

// Milliseconds until the next look at the clock: to the end of the second being shown, or, out of sight, to the end
// of the timer, at most half a minute. A few more, so the second has surely passed.
function wait(leftMs, shown) {
    if (!(leftMs >= 0 && isFinite(leftMs)))
        return shown ? 1000 : 30000
    if (!shown)
        return Math.max(20, Math.min(30000, leftMs + 20))
    return (leftMs % 1000 || (leftMs > 0 ? 1000 : 0)) + 20
}
