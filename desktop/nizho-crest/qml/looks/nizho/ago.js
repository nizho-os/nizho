.pragma library
// "9 min ago", from a time in milliseconds
function ago(when, now) {
    var s = Math.max(0, (now - when) / 1000), days = Math.floor(s / 86400)
    return s < 60 ? "just now" : s < 3600 ? Math.floor(s / 60) + " min ago" : s < 86400 ? Math.floor(s / 3600) + " h ago" : days === 1 ? "1 day ago" : days + " days ago"
}
