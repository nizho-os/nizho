.pragma library
// Pure text and state rules of the Dot media tile, so they can be tested without Plasma.
// A player is null (none found) or { identity, status, canPlay, canPause, canGoNext, canGoPrevious, track, artist,
// length, position } as the MPRIS player reports it (status is "Playing", "Paused", "Stopped" or anything else;
// length and position are microseconds). `hidden` says why the names may not be shown now ("shared": the screen is
// shared or recorded; "off" or "unread": nobody can tell) and is "" when they may; the buttons stay. No value is guessed: a control is enabled only when the player says it can do it.

var DOTS = 30
// 360 px of text at 2.4 px a cell (1.25x display) is 21 characters.
var MAX_CHARS = 21
var SEP = " \u00B7 "

// Player-supplied text is untrusted: control and direction-override characters are dropped, spaces collapsed.
function clean(s) {
    if (s === undefined || s === null)
        return ""
    return String(s).slice(0, 300)
        .replace(/[\u0000-\u001F\u007F-\u009F\u200B-\u200F\u202A-\u202E\u2066-\u2069\uFEFF]/g, " ")
        .replace(/\s+/g, " ").trim()
}

// The text cut to `max` characters with an ellipsis (counted by characters, not UTF-16 units).
function fit(s, max) {
    var chars = Array.from(s)
    if (chars.length <= max)
        return s
    return chars.slice(0, Math.max(0, max - 1)).join("").replace(/\s+$/, "") + "\u2026"
}

// `name` plus a fixed suffix: the name is cut so the suffix is always whole.
function withSuffix(name, suffix, max) {
    var room = max - Array.from(suffix).length
    if (name === "")
        return suffix.replace(/^ \u00B7 /, "")
    return fit(name, Math.max(1, room)) + suffix
}

// How many of the 30 dots are lit: the share of the track played, rounded down. 0 when the length is not known.
function lit(position, length) {
    var l = Number(length), p = Number(position)
    if (!(l > 0) || !(p >= 0))
        return 0
    return Math.max(0, Math.min(DOTS, Math.floor(p / l * DOTS)))
}

function view(p, tr) {
    var tl = tr || function (s) { return s }
    var idle = tl("NOT PLAYING")
    if (p === null || p === undefined)
        return { mode: "none", title: idle, line2: tl("NO PLAYER FOUND"), lit: 0, showPause: false,
                 playEnabled: false, prevEnabled: false, nextEnabled: false, who: "" }
    var hidden = p.hidden ? String(p.hidden) : ""
    var who = hidden !== "" ? "" : clean(p.identity)
    var status = String(p.status)
    var track = clean(p.track), artist = clean(p.artist)
    if (status === "Playing" || status === "Paused") {
        var playing = status === "Playing"
        var second = artist !== "" ? artist : who
        var title = track !== "" ? track : (who !== "" ? who : tl("UNKNOWN TRACK"))
        if (hidden !== "")
            title = tl("TITLE HIDDEN")
        var why = hidden === "shared" ? tl("SCREEN IS SHARED") : tl("CAN'T CHECK SHARING")
        return { mode: playing ? "playing" : "paused",
                 title: fit(title, MAX_CHARS),
                 line2: hidden !== "" ? fit(why, MAX_CHARS) : playing ? fit(second, MAX_CHARS) : withSuffix(second, SEP + tl("PAUSED"), MAX_CHARS),
                 lit: lit(p.position, p.length),
                 showPause: playing,
                 playEnabled: playing ? !!p.canPause : !!p.canPlay,
                 prevEnabled: !!p.canGoPrevious, nextEnabled: !!p.canGoNext, who: who }
    }
    // Stopped or unknown: idle rows; play is lit only while the player says it can play, and previous and next
    // stay faint.
    return { mode: "stopped", title: idle,
             line2: withSuffix(who !== "" ? who : tl("PLAYER"), SEP + tl("STOPPED"), MAX_CHARS),
             lit: 0, showPause: false, playEnabled: !!p.canPlay, prevEnabled: false, nextEnabled: false, who: who }
}

// What a screen reader says. `tr` is Plasma's i18n (or a stand-in that fills %1, %2 in order).
function accessibleName(v, tr) {
    var tl = tr || function (s) { return s }
    if (v.mode === "none")
        return tl("Media, no player found")
    if (v.mode === "stopped")
        return v.who !== "" ? tl("Media, %1, not playing", v.who) : tl("Media, not playing")
    return v.mode === "playing" ? tl("Media, playing: %1, %2", v.title, v.line2) : tl("Media, paused: %1, %2", v.title, v.line2)
}
