.pragma library
// What the privacy widget shows, from the captures nizho-privacy-dots publishes (the same source as the dots in
// the top bar). Pure functions, testable without Plasma.

var KINDS = ["camera", "microphone", "screen"]
// A kind stays "in use" this long after its last capture ends, then counts as recently used for a while
// (Android privacy indicator timings).
var linger = 5000
var recent = 15000

// The Captures JSON -> entries of a known kind. Same reading as Captures.js of the top bar.
function parse(text) {
    var raw
    try { raw = JSON.parse(text) } catch (e) { return [] }
    if (!Array.isArray(raw))
        return []
    var out = []
    for (var i = 0; i < raw.length; i++) {
        var r = raw[i]
        if (!r || typeof r !== "object" || KINDS.indexOf(r.kind) < 0)
            continue
        out.push({
            kind: r.kind,
            app_id: typeof r.app_id === "string" && r.app_id ? r.app_id : null,
            name: typeof r.name === "string" ? r.name : "",
            since: typeof r.since === "number" && r.since > 0 ? r.since : 0,
            // "app": only the name the app gave itself.
            source: r.source === "program" || r.source === "portal" ? r.source : "app"
        })
    }
    return out
}

// history: { kind: { names, reported, since, ended } }, ended 0 while capturing. Returns the new history, one
// row per kind { kind, state: "use" | "recent" | "idle", names, reported, since } and the milliseconds until a
// row changes by itself (0: none will).
function step(history, captures, now) {
    var next = {}, rows = [], wait = 0
    for (var i = 0; i < KINDS.length; i++) {
        var kind = KINDS[i]
        var mine = captures.filter(function (c) { return c.kind === kind })
        var h = history[kind]
        if (mine.length > 0) {
            var names = [], since = 0, reported = false
            for (var j = 0; j < mine.length; j++) {
                var n = mine[j].name || mine[j].app_id || ""
                if (names.indexOf(n) < 0)
                    names.push(n)
                if (mine[j].source === "app" && mine[j].name)
                    reported = true
                if (mine[j].since > 0 && (since === 0 || mine[j].since < since))
                    since = mine[j].since
            }
            h = { names: names, reported: reported, since: since, ended: 0 }
        } else if (h) {
            h = { names: h.names, reported: h.reported, since: h.since, ended: h.ended || now }
        }
        var state = "idle"
        if (h) {
            var age = h.ended ? now - h.ended : 0
            state = !h.ended || age < linger ? "use" : age < linger + recent ? "recent" : "idle"
            if (state === "idle")
                h = undefined
            else if (h.ended) {
                var left = (state === "use" ? linger : linger + recent) - age
                wait = wait === 0 ? left : Math.min(wait, left)
            }
        }
        if (h)
            next[kind] = h
        rows.push({ kind: kind, state: state, names: h ? h.names : [], reported: h ? h.reported : false,
                    since: h ? h.since : 0 })
    }
    return { history: next, rows: rows, wait: wait }
}
