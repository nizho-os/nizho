.pragma library
// The focus timer's rules and words. Pure functions so they can be tested without Plasma. The state is
// {mode, lengthMin, endEpoch, remainingMs, notified}: mode "idle", "running", "paused" or "done"; endEpoch is the absolute
// time a running timer ends (milliseconds since 1970); remainingMs what a paused one has left. A running timer's time
// left is always endEpoch minus the clock now, so a sleep or a restart of the desktop cannot change when it ends.
// `i18n` is Plasma's translation function; tests pass a stand-in.

var minLength = 1
var maxLength = 99

function clampLength(m) { return Math.max(minLength, Math.min(maxLength, Math.round(m))) }

// The length after `steps` steps of one minute up (direction 1) or down (-1).
function stepLength(lengthMin, direction, steps) {
    return clampLength(lengthMin + direction * (steps === undefined ? 1 : steps))
}

function fresh(lengthMin) {
    return { mode: "idle", lengthMin: clampLength(lengthMin), endEpoch: 0, remainingMs: 0, notified: false, late: false }
}

// A timer found done more than this long after its end (a long sleep, a desktop that was off, or the clock moved) says
// only DONE: from a wall clock alone these cannot be told apart, so the end time is shown only when it is surely true.
var LATE_MS = 120000
// A running timer cannot honestly have more than its own length left; more means the clock moved back.
function cap(s, ms) { return Math.min(ms, s.lengthMin * 60000) }

// A saved state read back from the settings: anything odd becomes idle, and a running timer whose end has passed is done
// (without sending its notification again if one was sent).
function restore(saved, now) {
    var mode = saved.mode
    var s = fresh(saved.lengthMin > 0 ? saved.lengthMin : 25)
    s.notified = saved.notified === true
    s.late = saved.late === true
    if (mode === "running" && saved.endEpoch > 0) {
        s.mode = "running"
        s.endEpoch = saved.endEpoch
        return tick(s, now)
    }
    if (mode === "paused" && saved.remainingMs > 0) {
        s.mode = "paused"
        s.remainingMs = Math.min(saved.remainingMs, maxLength * 60000)
        return s
    }
    if (mode === "done" && saved.endEpoch > 0) {
        s.mode = "done"
        s.endEpoch = saved.endEpoch
        return s
    }
    s.notified = false
    s.late = false
    return s
}

// Time left in milliseconds.
function remaining(s, now) {
    switch (s.mode) {
    case "running": return cap(s, Math.max(0, s.endEpoch - now))
    case "paused": return s.remainingMs
    case "done": return 0
    }
    return s.lengthMin * 60000
}

// A running timer whose end has come is done (the time it ended stays endEpoch; `late` when found long after).
// One whose end is more than a length (and a minute) away has had the clock moved back: it is re-based to one length
// from the new clock, never shown with more time than it was set for.
function tick(s, now) {
    if (s.mode !== "running") return s
    if (now >= s.endEpoch)
        return { mode: "done", lengthMin: s.lengthMin, endEpoch: s.endEpoch, remainingMs: 0, notified: s.notified, late: now - s.endEpoch > LATE_MS }
    if (s.endEpoch - now > s.lengthMin * 60000 + 60000)
        return { mode: "running", lengthMin: s.lengthMin, endEpoch: now + s.lengthMin * 60000, remainingMs: 0, notified: s.notified, late: false }
    return s
}

// What a click or Space does: start, pause, resume, or (done) go back to idle.
function press(s, now) {
    switch (s.mode) {
    case "idle": return { mode: "running", lengthMin: s.lengthMin, endEpoch: now + s.lengthMin * 60000, remainingMs: 0, notified: false, late: false }
    case "running": return { mode: "paused", lengthMin: s.lengthMin, endEpoch: 0, remainingMs: Math.max(1, cap(s, s.endEpoch - now)), notified: false, late: false }
    case "paused": return { mode: "running", lengthMin: s.lengthMin, endEpoch: now + s.remainingMs, remainingMs: 0, notified: false, late: false }
    }
    return fresh(s.lengthMin)
}

// Escape or the right-click menu: only a paused or finished timer is reset (a running one is paused first).
function canReset(s) { return s.mode === "paused" || s.mode === "done" }
function reset(s) { return canReset(s) ? fresh(s.lengthMin) : s }

// The length can be set only while idle.
function canSet(s) { return s.mode === "idle" }

function marked(s) { return { mode: s.mode, lengthMin: s.lengthMin, endEpoch: s.endEpoch, remainingMs: s.remainingMs, notified: true, late: s.late } }

// mm:ss for a time left, rounded UP to the second so a new timer reads its full length and 00:00 means done.
function clockText(ms) {
    var secs = Math.ceil(Math.max(0, ms) / 1000)
    var m = Math.floor(secs / 60), s = secs % 60
    return (m < 10 ? "0" : "") + m + ":" + (s < 10 ? "0" : "") + s
}

// A time of day (epoch milliseconds) in the system's 12 or 24 hour style: "16:57" or "4:57 PM".
function timeOfDay(epoch, twelveHour) {
    var d = new Date(epoch), h = d.getHours(), m = d.getMinutes()
    var mm = (m < 10 ? "0" : "") + m
    if (!twelveHour)
        return (h < 10 ? "0" : "") + h + ":" + mm
    return ((h + 11) % 12 + 1) + ":" + mm + " " + (h < 12 ? "AM" : "PM")
}

// The caption: always the tile's name; the state is spelled out so the colour is not the only sign.
function caption(s, i18n) {
    switch (s.mode) {
    case "running": return i18n("FOCUS TIMER · RUNNING")
    case "paused": return i18n("FOCUS TIMER · PAUSED")
    case "done": return i18n("FOCUS TIMER · DONE")
    }
    return i18n("FOCUS TIMER")
}

// The line under the number. `focused` is keyboard focus: the foot then names the key.
function foot(s, focused, twelveHour, i18n) {
    switch (s.mode) {
    case "running": return i18n("ENDS %1", timeOfDay(s.endEpoch, twelveHour))
    case "paused": return focused ? i18n("SPACE RESUMES") : i18n("CLICK TO RESUME")
    case "done": return s.late ? i18n("DONE") : i18n("DONE AT %1", timeOfDay(s.endEpoch, twelveHour))
    }
    return focused ? i18n("SPACE STARTS") : i18n("CLICK TO START")
}

// The notification when it is done.
function notificationText(s, twelveHour, i18n) {
    return s.late ? i18n("Focus timer finished") : i18n("Done at %1", timeOfDay(s.endEpoch, twelveHour))
}

// For a screen reader: the name changes only when the state or the minute does, never every second.
function accessibleName(s, now, twelveHour, i18n, i18np) {
    switch (s.mode) {
    case "running": return i18n("Focus timer, running, ends at %1", timeOfDay(s.endEpoch, twelveHour))
    case "paused": return i18n("Focus timer, paused")
    case "done": return s.late ? i18n("Focus timer, done") : i18n("Focus timer, done at %1", timeOfDay(s.endEpoch, twelveHour))
    }
    return i18n("Focus timer, %1", i18np("%1 minute", "%1 minutes", s.lengthMin))
}

function accessibleDescription(s, now, i18np) {
    if (s.mode === "running" || s.mode === "paused") {
        var minutes = Math.ceil(remaining(s, now) / 60000)
        return i18np("%1 minute left", "%1 minutes left", minutes)
    }
    return ""
}
