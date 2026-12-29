.pragma library
.import "Captures.js" as Captures
// The Dot privacy tile's rows and words. Pure functions so they can be tested without Plasma. `i18n` is Plasma's
// translation function; tests pass a stand-in.
//
// Input (read from D-Bus by main.qml; any part may be missing):
//   captures       array from Captures.parse (the session service org.nizho.PrivacyIndicator), or null when that
//                  service is not running
//   nizhod         null when nizhod does not answer, else {DnsStatus, DnsOwn, Firewall, PhoneLinkAtHome, RemoteLoginAtHome,
//                  LastCheck}
//   recent         {camera: {name, quoted, until}, microphone: {...}} for a device used in the last 15 seconds
//   now            milliseconds since 1970
// Rules: a value that could not be read is UNKNOWN, never ON; "NONE SEEN" says what was looked for and not found;
// a name an app gave itself is in quotes and the caption says so; no red and no accent (inverted chips carry attention).

var RECENT_MS = 15000
var KINDS = ["camera", "microphone", "screen"]

function displayName(c) { return (c && (c.name || c.app_id)) || "An app" }

// The list from the indicator's `Captures` value: null (UNKNOWN) unless the service is on the bus AND a value that is a
// JSON list arrived. A value still on its way, or a damaged one, is not "nothing is being captured".
function readCaptures(registered, value) {
    if (!registered || value === undefined || value === null) return null
    return Captures.parseStrict(String(value))
}

// Programs from these folders are the system's own; anything else is marked.
function fromSystemFolder(path) { return /^\/(usr|opt)\//.test(path) }

// Who has a device now: {name, quoted, more, selfNamed, outside} or null. The first capture of the kind in the order
// received is the one named; `more` counts the other captures by identity (kind, name, path, app id), so two programs
// with one name are two. `quoted`: the named one chose its own name; `selfNamed`: any holder did. `outside`: a program
// that runs from outside /usr and /opt.
function holder(captures, kind) {
    var list = (captures || []).filter(function (c) { return c.kind === kind })
    if (list.length === 0) return null
    var seen = [], first = list[0], selfNamed = false, outside = false
    for (var i = 0; i < list.length; i++) {
        var c = list[i], id = [c.kind, c.name, c.path, c.app_id].join("\u0000")
        if (seen.indexOf(id) < 0) seen.push(id)
        if (c.source === "app" && c.name) selfNamed = true
        if (c.source === "program" && c.path && !fromSystemFolder(c.path)) outside = true
    }
    return { name: displayName(first), quoted: first.source === "app" && !!first.name, more: seen.length - 1, selfNamed: selfNamed, outside: outside }
}

// What the model should remember about a device that has just stopped, so the tile can say RECENTLY USED.
function remember(previousHolder, now) {
    return previousHolder ? { name: previousHolder.name, quoted: previousHolder.quoted, until: now + RECENT_MS } : null
}

// Follow the holders from one reading to the next. Returns {holders, recent}: `recent` keeps a device that has just
// stopped for RECENT_MS, and drops one that is in use again or whose time is up. With no reading (the service is not
// running) nothing is known and no device is remembered.
function track(previous, captures, recent, now) {
    var holders = {}, kept = {}
    if (captures === null || captures === undefined) return { holders: holders, recent: kept }
    for (var i = 0; i < KINDS.length; i++) {
        var k = KINDS[i], h = holder(captures, k)
        holders[k] = h
        if (h) continue
        if (previous && previous[k]) kept[k] = remember(previous[k], now)
        else if (recent && recent[k] && now < recent[k].until) kept[k] = recent[k]
    }
    return { holders: holders, recent: kept }
}

var ROW_LABEL = { camera: "CAMERA", microphone: "MICROPHONE", screen: "SCREEN" }
var ROW_ICON = { camera: "camera", microphone: "mic", screen: "monitor" }

function captureRow(kind, state, i18n) {
    var key = ROW_LABEL[kind]
    var label = kind === "camera" ? i18n("CAMERA") : kind === "microphone" ? i18n("MICROPHONE") : i18n("SCREEN")
    if (state.captures === null || state.captures === undefined)
        return { key: key, label: label, kind: "chip", text: i18n("UNKNOWN"), spoken: i18n("unknown") }
    var h = holder(state.captures, kind)
    if (h) {
        var shown = h.quoted ? "\"" + h.name + "\"" : h.name
        if (h.more > 0) shown += " +" + h.more
        var hints = []
        if (h.selfNamed) hints.push(i18n("A name an app gave itself. It was not checked."))
        if (h.outside) hints.push(i18n("A program that runs from outside /usr and /opt."))
        return { key: key, label: label, kind: "use", text: shown, icon: ROW_ICON[kind], tint: "kind", capture: kind,
                 quoted: h.quoted, hint: hints.join(" "),
                 spoken: h.quoted ? i18n("in use, named by the app: %1", h.name) : h.outside ? i18n("in use by %1, a program from outside /usr and /opt", h.name) : i18n("in use by %1", h.name) }
    }
    var r = state.recent && state.recent[kind]
    if (r && state.now < r.until)
        return { key: key, label: label, kind: "use", text: i18n("RECENTLY USED"), icon: ROW_ICON[kind], tint: "sub", capture: kind,
                 quoted: false, hint: "", spoken: i18n("recently used") }
    return { key: key, label: label, kind: "none", text: i18n("NONE SEEN"), spoken: i18n("none seen") }
}

// nizhod's reading, or null when it cannot be trusted: no answer, no check taken yet (LastCheck 0, and Firewall then
// still holds its default), or a check older than 3 x its longest interval (180 s): a stuck nizhod keeps its last value.
var STALE_SECS = 180
function live(state) {
    var n = state.nizhod
    if (!n || !(n.LastCheck > 0)) return null
    if (state.now / 1000 - n.LastCheck > STALE_SECS) return null
    return n
}

// A DNS server the person chose or allowed on a network in use, from nizhod's Settings: "" for none, "own", "failed" when
// the last test lookup there failed, "vpn" when it is asked beside a VPN's. The same rules as in plasma-statuspill Rows.js.
function ownDns(settings) {
    function plain(v) { return v !== null && typeof v === "object" && v.value !== undefined ? v.value : v }
    var list = plain(settings), out = ""
    if (!list || typeof list !== "object" || list.length === undefined) return ""
    for (var i = 0; i < list.length; i++) {
        var e = plain(list[i])
        if (!e || plain(e.id) !== "dns" || ["typed", "allowed"].indexOf(plain(e.here)) < 0) continue
        if (plain(e.test) === "failed") return "failed"
        if (plain(e.beside_vpn) === "yes") out = "vpn"
        else if (plain(e.here_own) && out === "") out = "own"
    }
    return out
}

function dnsRow(state, i18n) {
    var label = i18n("ENCRYPTED DNS")
    var d = live(state) ? live(state).DnsStatus : undefined, own = live(state) ? live(state).DnsOwn : ""
    if ((d === "Encrypted" || d === "ForcedPlaintext") && own === "failed")
        return { key: "DNS", label: label, kind: "chip", text: i18n("NOT REACHED"), spoken: i18n("the last test lookup at the DNS server you chose failed") }
    if ((d === "Encrypted" || d === "ForcedPlaintext") && own === "vpn")
        return { key: "DNS", label: label, kind: "chip", text: i18n("BESIDE VPN"), spoken: i18n("a VPN is on, but names are looked up at this network's server too") }
    if (d === "Encrypted" && own === "own") return { key: "DNS", label: label, kind: "on", text: i18n("ON"), spoken: i18n("on, with the DNS server you chose") }
    if (d === "Encrypted") return { key: "DNS", label: label, kind: "on", text: i18n("ON"), spoken: i18n("on") }
    if (d === "PausedForSignIn") return { key: "DNS", label: label, kind: "chip", text: i18n("PAUSED"), spoken: i18n("paused so the network's sign-in page can load") }
    if (d === "ServerUnreachable") return { key: "DNS", label: label, kind: "chip", text: i18n("NOT REACHED"), spoken: i18n("set up, but its server could not be reached on this network") }
    if (d === "Plaintext" || d === "Degraded") return { key: "DNS", label: label, kind: "chip", text: i18n("NOT ON"), spoken: i18n("not on") }
    // Known, and no fault: the person allowed unencrypted DNS on this network, or a VPN answers with its own server.
    if (d === "ForcedPlaintext") return { key: "DNS", label: label, kind: "chosen", text: i18n("OFF HERE"), spoken: i18n("off on this network, as you chose") }
    if (d === "VpnDns") return { key: "DNS", label: label, kind: "vpn", text: i18n("VPN'S DNS"), spoken: i18n("the VPN's DNS server answers") }
    // Offline, Error, anything new, or no answer from nizhod: not checked, so never ON.
    return { key: "DNS", label: label, kind: "chip", text: i18n("UNKNOWN"), spoken: i18n("unknown") }
}

function exceptions(state) {
    var n = live(state) || {}
    return (n.PhoneLinkAtHome === true ? 1 : 0) + (n.RemoteLoginAtHome === true ? 1 : 0)
}

function firewallRow(state, i18n, i18np) {
    var label = i18n("FIREWALL")
    var f = live(state) ? live(state).Firewall : undefined
    if (f === true) {
        var n = exceptions(state)
        if (n > 0)
            return { key: "FIREWALL", label: label, kind: "on", text: i18np("ON · %1 EXCEPTION", "ON · %1 EXCEPTIONS", n),
                     spoken: i18np("on, with %1 exception on home networks", "on, with %1 exceptions on home networks", n) }
        return { key: "FIREWALL", label: label, kind: "on", text: i18n("ON"), spoken: i18n("on") }
    }
    if (f === false) return { key: "FIREWALL", label: label, kind: "chip", text: i18n("NOT ON"), spoken: i18n("not on") }
    return { key: "FIREWALL", label: label, kind: "chip", text: i18n("UNKNOWN"), spoken: i18n("unknown") }
}

function rows(state, i18n, i18np) {
    return [captureRow("camera", state, i18n), captureRow("microphone", state, i18n), captureRow("screen", state, i18n), dnsRow(state, i18n), firewallRow(state, i18n, i18np)]
}

// The caption: PRIVACY, with the one thing worth knowing next to it. Priority: a paused DNS (its sign-in page), then
// exceptions on home networks, then a name an app gave itself.
function caption(state, i18n) {
    if (live(state) && live(state).DnsStatus === "PausedForSignIn") return i18n("PRIVACY · SIGN-IN PAGE")
    if (live(state) && live(state).Firewall === true && exceptions(state) > 0) return i18n("PRIVACY · HOME NETWORK")
    var outside = false
    for (var i = 0; i < KINDS.length; i++) {
        var h = holder(state.captures, KINDS[i])
        if (h && h.selfNamed) return i18n("PRIVACY · NAMED BY APP")
        if (h && h.outside) outside = true
    }
    if (outside) return i18n("PRIVACY · USER PROGRAM")
    return i18n("PRIVACY")
}

// For a screen reader: the same facts in words. It changes only when a row does.
function accessibleName(state, i18n, i18np) {
    var parts = [], r = rows(state, i18n, i18np)
    for (var i = 0; i < r.length; i++)
        parts.push(i18n("%1: %2", r[i].label.toLowerCase(), r[i].spoken))
    return i18n("Privacy. %1", parts.join(". "))
}
