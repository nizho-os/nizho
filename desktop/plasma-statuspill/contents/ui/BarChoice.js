// When a top bar changes how it hides. Choices arrive as file names in ~/.config/nizho-bar:
//   all-<when>-hidden | all-<when>-shown            Settings, for every Nizho top bar
//   screen-<when>-shown-<screen> | ...-back-<screen> Crest's "Show top bar" and "Hide top bar"
// Each is applied once by each bar. After that the panel's own setting stands, whoever changes it.
// "hidden" is a rule of our own, which Plasma does not have: the bar goes only while a window fills its screen
// (maximised or full screen). A window snapped to a half, or a small one at the top, leaves it there.
.pragma library

var NONE = 0, DODGE = 2   // PanelView::VisibilityMode
var words = ["none", "autohide", "dodgewindows", "windowsgobelow"]

function word(mode) { return words[mode] || "none" }
function safe(name) { return String(name).replace(/[^A-Za-z0-9_.-]/g, "_") }

// A choice's number is the time it was made, in milliseconds. One more than a day ahead of the clock counts
// as none: a clock that was ahead and is set right, or a made-up name, must not block later choices.
var AHEAD = 86400000
function when(text, now) { return /^\d{13}$/.test(String(text)) && Number(text) <= now + AHEAD ? Number(text) : 0 }

// The mode to set (-1: leave the bar alone) and what this bar has seen since.
function decide(names, screen, seen, mode, now) {
    if (now === undefined) now = Date.now()
    var all = null, one = null
    var me = safe(screen)
    for (var i = 0; i < names.length; i++) {
        var a = /^all-(\d+)-(hidden|shown)$/.exec(names[i])
        if (a && when(a[1], now) && (!all || Number(a[1]) > Number(all[1]))) all = a
        var s = /^screen-(\d+)-(shown|back)-(.+)$/.exec(names[i])
        if (s && when(s[1], now) && s[3] === me && (!one || Number(s[1]) > Number(one[1]))) one = s
    }
    var next = { all: seen.all, screen: seen.screen, was: seen.was }
    var want = mode
    if (all && Number(all[1]) > when(seen.all, now)) {
        next.all = all[1]
        next.was = 0
        want = all[2] === "hidden" ? DODGE : NONE
    }
    if (one && Number(one[1]) > when(seen.screen, now)) {
        next.screen = one[1]
        if (!all || Number(one[1]) > Number(all[1])) {   // else Settings has spoken since
            if (one[2] === "shown") {
                if (want !== NONE) next.was = want
                want = NONE
            } else want = next.was > 0 ? next.was : DODGE
        }
    }
    return { mode: want === mode ? -1 : want, seen: next }
}

// Does one of these windows of the bar's screen and desktop fill the screen? [{ max, full, min }]
function fills(rows) {
    for (var i = 0; i < rows.length; i++)
        if (!rows[i].min && (rows[i].max || rows[i].full)) return true
    return false
}
// Under the rule the panel is on "dodge windows" while a window fills the screen (that window covers it, a push
// at the edge still brings it), else always shown.
function held(filled) { return filled ? DODGE : NONE }
// What a bar is said to be: under the rule "hidden" is the choice, shown at the moment or not.
function said(ours, mode) { return ours ? DODGE : mode }
// The rule ends when the panel is found in a way the rule did not set: Plasma's panel settings changed it.
// A bar without a panel for a moment (mode -1, a screen going or coming) has not been changed.
function ours(was, mode, filled) { return !!was && (mode < 0 || mode === held(filled)) }
