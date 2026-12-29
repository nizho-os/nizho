.pragma library

// Shared text for the privacy indicator. The top-bar dots and the quick-settings list both read the
// `Captures` property of org.nizho.PrivacyIndicator, so the wording lives here once.
// Keep desktop/plasma-statuspill and desktop/plasma-quicksettings copies identical
// (scripts/test-qml-accent-copies.py checks it).
//
// A capture: {app_id, kind: camera|microphone|screen, name, path, since (unix seconds, 0 = unknown),
//             source: program|portal|app}

var KINDS = ["camera", "microphone", "screen"]
// Never the accent. Two sets, one per bar: each dot keeps at least 3:1 against its bar (7 Dec/10 Dec readings:
// dark bar 7.4/8.5/5.3:1; light bar, luminance about 0.62, 3.9/4.0/4.0:1).
// Keep in step with COLOURS and COLOURS_LIGHT in nizho-privacy-dots/src/motion.rs (a test there compares them).
var COLOURS = { camera: "#3fbf7f", microphone: "#f0a63a", screen: "#4f8fe0" }         // dark bar
var COLOURS_LIGHT = { camera: "#17714a", microphone: "#8f5300", screen: "#2c5fb3" }   // light bar
var ICONS = { camera: "camera-web-symbolic", microphone: "audio-input-microphone-symbolic", screen: "monitor-symbolic" }
var LABELS = { camera: "Camera", microphone: "Microphone", screen: "Screen sharing" }

function colour(kind, onLight) { return (onLight ? COLOURS_LIGHT : COLOURS)[kind] || "" }

// Whether the bar is light, judged from its text colour (dark text = light bar). The same rule as
// light_text() in nizho-privacy-dots/src/motion.rs.
function lightBar(textColor) {
    if (!textColor) return false
    return 0.2126 * textColor.r + 0.7152 * textColor.g + 0.0722 * textColor.b < 0.5
}
function label(kind) { return LABELS[kind] || "" }
function icon(kind) { return ICONS[kind] || "" }

// What to call the app: its name, else its portal app ID, else "An app".
function displayName(c) { return (c && (c.name || c.app_id)) || "An app" }
// Its name is only what it says about itself. Without any name (another account's program that opened the device
// itself) nothing was said.
function selfNamed(c) { return c.source === "app" && c.name !== "" }

// JSON text -> array of captures, camera first, then microphone, then screen. Bad JSON, non-arrays and
// entries of an unknown kind give nothing. Order inside a kind is kept as received.
function parse(text) { return parseStrict(text) || [] }

// Like parse(), but null when the text is not a JSON list: a damaged reading is not "nothing is being captured".
function parseStrict(text) {
    var raw
    try { raw = JSON.parse(text) } catch (e) { return null }
    if (!Array.isArray(raw)) return null
    var out = []
    for (var i = 0; i < raw.length; i++) {
        var r = raw[i]
        if (!r || typeof r !== "object" || KINDS.indexOf(r.kind) < 0) continue
        out.push({
            app_id: typeof r.app_id === "string" && r.app_id ? r.app_id : null,
            kind: r.kind,
            name: typeof r.name === "string" ? r.name : "",
            path: typeof r.path === "string" && r.path ? r.path : null,
            since: typeof r.since === "number" && r.since > 0 ? r.since : 0,
            source: r.source === "program" || r.source === "portal" ? r.source : "app",
            _i: i
        })
    }
    out.sort(function (a, b) { return KINDS.indexOf(a.kind) - KINDS.indexOf(b.kind) || a._i - b._i })
    for (var j = 0; j < out.length; j++) delete out[j]._i
    return out
}

// Kinds in use, in fixed order, each once.
function kindsActive(list) {
    var out = []
    for (var i = 0; i < KINDS.length; i++)
        for (var j = 0; j < (list || []).length; j++)
            if (list[j].kind === KINDS[i]) { out.push(KINDS[i]); break }
    return out
}

// Hover text for the dots: "Camera: Zoom · Microphone: Zoom". Apps of one kind are joined with ", ".
function tooltip(list) {
    var parts = []
    var kinds = kindsActive(list)
    for (var i = 0; i < kinds.length; i++) {
        var names = []
        for (var j = 0; j < list.length; j++) {
            if (list[j].kind !== kinds[i]) continue
            var n = displayName(list[j])
            // A name the app chose itself is not something we checked: say so.
            if (selfNamed(list[j])) n += " (name given by the app)"
            else if (!list[j].name && list[j].source === "app") n += " (could not be named)"
            if (names.indexOf(n) < 0) names.push(n)
        }
        parts.push(label(kinds[i]) + ": " + names.join(", "))
    }
    return parts.join(" · ")
}

// Quick-settings detail: what the source can actually tell us.
function detail(c) {
    var l = label(c.kind)
    if (c.source === "program" && c.path) return l + " · " + c.path
    if (c.source === "portal" && c.app_id) return l + " · " + c.app_id
    return l + (c.name === "" ? " · could not be named" : " · name given by the app")
}

// "HH:mm" in local time, 24-hour. Callers that follow the locale pass their own formatter(Date).
function clock(date) {
    function p(n) { return (n < 10 ? "0" : "") + n }
    return p(date.getHours()) + ":" + p(date.getMinutes())
}

// "since 09:41", or "" when the start time is unknown.
function since(c, formatter) {
    if (!c || !(c.since > 0)) return ""
    return "since " + (formatter || clock)(new Date(c.since * 1000))
}

// One line of the quick-settings list: {title, detail, since}. `formatter(Date)` follows the user's locale.
function row(c, formatter) {
    return { title: displayName(c), detail: detail(c), since: since(c, formatter) }
}
