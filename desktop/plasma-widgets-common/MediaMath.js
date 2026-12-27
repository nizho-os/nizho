.pragma library
// Media helpers. Pure functions, testable without Plasma.

// Only a cover that is already on this computer is shown: the desktop shell fetches nothing.
function localArt(url) {
    var u = String(url || "")
    return /^file:\/\/\//i.test(u) || /^data:image\//i.test(u) ? u : ""
}

// What an app says is playing, made fit to draw: at most 300 letters (as in the Dot style), on one line, without the
// marks that turn the reading direction round. The joiners that some scripts need stay.
function clean(text) {
    if (text === undefined || text === null)
        return ""
    return String(text).slice(0, 300)
        .replace(/[\uD800-\uDBFF]$/, "")
        .replace(/[\u061C\u200B\u200E\u200F\u202A-\u202E\u2066-\u2069\uFEFF]/g, "")
        .replace(/[\u0000-\u0020\u007F-\u009F\u2028\u2029]+/g, " ").trim()
}

// "1:12", "1:05:00" from microseconds.
function time(us) {
    var s = Math.max(0, Math.floor(us / 1000000))
    var h = Math.floor(s / 3600), m = Math.floor(s % 3600 / 60), sec = s % 60
    var two = function (v) { return (v < 10 ? "0" : "") + v }
    return h > 0 ? h + ":" + two(m) + ":" + two(sec) : m + ":" + two(sec)
}

// Milliseconds between two looks at the position for a bar of 128 pixels with no time beside it: about one pixel
// of the bar, between one and ten seconds. lengthUs: the track's length, 0 when the app does not say.
function barStep(lengthUs) {
    return Math.max(1000, Math.min(10000, Math.round(lengthUs / 1000 / 128)))
}
