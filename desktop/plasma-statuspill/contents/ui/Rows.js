.pragma library

// The six checks nizhod reports. `kind` says how its value turns into a state.
var ROWS = [
    { id: "dns",       title: "Encrypted DNS (DoT)", name: "Encrypted DNS",            prop: "DnsStatus",      kind: "dns" },
    { id: "mac",       title: "MAC randomization",   name: "Private network address",  prop: "MacRandomization", kind: "bool" },
    { id: "hostname",  title: "Hostname privacy",    name: "Computer name",            prop: "HostnamePrivacy", kind: "bool" },
    { id: "ipv6",      title: "IPv6 privacy",        name: "Temporary IPv6 addresses", prop: "Ipv6Privacy",    kind: "bool" },
    { id: "sandbox",   title: "Browser sandbox",     name: "Sandboxed browser",        prop: "BrowserSandbox", kind: "sandbox" },
    { id: "firewall",  title: "Firewall",            name: "Firewall",                 prop: "Firewall",       kind: "bool" }
]
// Exceptions the user turned on, read alongside the rows. They open a port on home networks only, so the
// firewall still counts as in place, but the count never stands alone while one is on.
var EXCEPTIONS = ["PhoneLinkAtHome", "RemoteLoginAtHome"]
function exceptionsNote(values) {
    if (!values) return ""
    var phone = values.PhoneLinkAtHome === true, remote = values.RemoteLoginAtHome === true
    return phone && remote ? "phone link and remote login on at home"
         : phone ? "phone link on at home"
         : remote ? "remote login on at home" : ""
}
var STALE_SECS = 90   // nizhod checks about every 60 s; the tray expires a check after three 30 s polls

var CONFIGURED = "Configured", ATTENTION = "Needs attention", NOT_SET = "Needs attention", UNAVAILABLE = "Unavailable"
// Encrypted DNS is off on the running connection for a sign-in page. The Dashboard's words (checks.rs, Row::Paused),
// and out like "Needs attention": counted and named the same way. scripts/test-privacy-words.py compares the two lists.
var PAUSED = "Paused for sign-in"
function isOut(state) { return state === ATTENTION || state === PAUSED }
// A VPN is on and its own DNS server answers the lookups: not counted as in place, and not a fault.
var VPN_DNS = "Using the VPN's DNS"
// Set up, but the network has given this computer no temporary IPv6 address. The same.
var NO_TEMPORARY = "No temporary address"
// A choice of the person's own is in use. Not counted as in place, and not a fault.
var CHANGED = "Changed from default", CHANGED_PLAIN = "Changed, not encrypted"
function isChanged(state) { return state === CHANGED || state === CHANGED_PLAIN }
// A choice of the person's own is missing after going back a version: Nizho's own setting is used until
// they decide. The same ring, and no fault.
var MISSING = "Your choice is missing"
function hasRing(state) { return isChanged(state) || state === MISSING }

// Turn one reported value into a state. Anything unclear is Unavailable, never Configured.
function stateOf(kind, value) {
    if (value === undefined || value === null) return UNAVAILABLE
    if (kind === "bool") return value === true ? CONFIGURED : NOT_SET
    if (kind === "dns") {
        if (value === "Encrypted") return CONFIGURED
        // "Error": nizhod could not tell. The Dashboard says the same for it.
        if (value === "Plaintext" || value === "Degraded" || value === "Error") return ATTENTION
        if (value === "PausedForSignIn") return PAUSED
        // The person allowed it on a network in use.
        if (value === "ForcedPlaintext") return CHANGED_PLAIN
        if (value === "VpnDns") return VPN_DNS
        // Set up, but lookups to its server fail on this network: needs attention.
        if (value === "ServerUnreachable") return ATTENTION
        // No internet on this network: encrypted DNS can't be checked, so it never counts as in place.
        if (value === "Offline") return UNAVAILABLE
        return UNAVAILABLE
    }
    if (kind === "sandbox") {
        if (value === "Persistent" || value === "Ephemeral" || value === "PrivateWorkspace") return CONFIGURED
        if (value === "None") return NOT_SET
        return UNAVAILABLE
    }
    return UNAVAILABLE
}

// nizhod's Settings property as a list of plain maps; empty when it is missing or something else.
function entries(settings) {
    function plain(v) { return v !== null && typeof v === "object" && v.value !== undefined ? v.value : v }
    var list = plain(settings)
    if (list === undefined || list === null || typeof list !== "object" || list.length === undefined) return []
    var out = []
    for (var i = 0; i < list.length; i++) {
        var from = plain(list[i]), to = {}
        for (var k in from) to[k] = String(plain(from[k]))
        out.push(to)
    }
    return out
}

// The state of one of ROWS, with what the person chose. The same rules as in Settings
// (nizho-dashboard/src/checks.rs and dns.rs).
function stateWith(row, value, entries) {
    var state = checkedState(row, value, entries)
    var asks = entries.some(function (e) { return e.id === row.id && e.missing !== undefined })
    return asks && (state === CONFIGURED || isChanged(state) || state === VPN_DNS || state === NO_TEMPORARY) ? MISSING : state
}
function checkedState(row, value, entries) {
    var state = stateOf(row.kind, value)
    if ((row.id === "hostname" || row.id === "ipv6" || row.id === "firewall") && state === CONFIGURED) {
        if (entries.some(function (e) { return e.id === row.id && e.chosen === "yes" })) return CHANGED
        return row.id === "ipv6" && entries.some(function (e) { return e.id === "ipv6" && e.in_use === "none" }) ? NO_TEMPORARY : state
    }
    if (row.id === "dns" && (value === "Encrypted" || value === "ForcedPlaintext")) {
        var here = entries.filter(function (e) { return e.id === "dns" && (e.here === "typed" || e.here === "allowed") })
        if (here.some(function (e) { return e.test === "failed" || e.beside_vpn === "yes" || e.beside_network === "yes" || e.decides === "unknown" })) return ATTENTION
        var own = here.filter(function (e) { return e.here_own })
        if (!own.length) return state
        return own.some(function (e) { return e.encrypted !== "yes" }) ? CHANGED_PLAIN : CHANGED
    }
    return state
}

// Which names a VPN is asked for without encryption, or why they may not be found; "" without such a VPN. The words of
// Settings (nizho-dashboard/src/dns.rs, dns_own_names_words).
function ownNames(entries) {
    return entries.filter(function (e) { return e.id === "dns-vpn" }).map(function (e) {
        return e.how === "plain" ? "Names of " + e.domains + " are looked up inside the VPN, without DNS encryption."
             : e.how === "public" ? "Names of " + e.domains + " may not be found. The VPN claims every name under " + e.what + ", so Nizho asks its server only with encryption."
             : e.how === "outside" ? "Names of " + e.domains + " may not be found. The VPN's DNS server " + e.what + " is not reached through the VPN, so Nizho asks it only with encryption."
             : ""
    }).filter(function (t) { return t !== "" }).join(" ")
}

function count(states, wanted) { return states.filter(wanted).length }

// "ok" all in place, "changed" all in place, as the person set them or theirs to decide, else "partial".
function level(states) {
    if (states.every(function (s) { return s === CONFIGURED })) return "ok"
    return states.every(function (s) { return s === CONFIGURED || hasRing(s) }) ? "changed" : "partial"
}

// "6 of 6 settings in place", "5 of 6 in place", "4 of 6 in place, 1 changed, 1 needs attention",
// "5 of 6 in place, 1 to decide".
function words(states) {
    var n = count(states, function (s) { return s === CONFIGURED })
    var changed = count(states, isChanged), out = count(states, isOut)
    var decide = count(states, function (s) { return s === MISSING })
    if (n === states.length) return n + " of " + n + " settings in place"
    var text = n + " of " + states.length + " in place"
    if (!changed && !decide) return text
    return text + (changed ? ", " + changed + " changed" : "") + (decide ? ", " + decide + " to decide" : "") + (out === 0 ? "" : out === 1 ? ", 1 needs attention" : ", " + out + " need attention")
}

// When exactly one setting is out and needs attention (a gap or a failed check), its title; otherwise "".
// What the person changed, or has to decide, is not out.
// Unclear or stale states never get a name: they are not known to be out.
function singleOut(states) {
    var out = -1
    for (var i = 0; i < states.length; i++) {
        if (states[i] === CONFIGURED || hasRing(states[i])) continue
        if (out >= 0) return ""
        out = i
    }
    return out >= 0 && isOut(states[out]) ? ROWS[out].title : ""
}

// Without internet (Internet.qml's `kind`) nizhod cannot check encrypted DNS: that is no fault. Neither is a DNS server
// that cannot be reached before the person has signed in to the network. `dns` is nizhod's DnsStatus.
function dnsWaits(kind, dns) { return kind !== "" && dns === "Offline" || kind === "sign-in" && dns === "ServerUnreachable" }
// The states without what only the missing internet takes away. What is still out is out by itself.
function judged(states, kind, dns) {
    if (kind === "") return states
    return states.map(function (s, i) {
        return s === VPN_DNS || s === NO_TEMPORARY || ROWS[i].id === "dns" && dnsWaits(kind, dns) ? CONFIGURED : s
    })
}
// What the pill says about the network instead of the settings; "" when a setting is out, which comes first.
function netWords(states, kind, dns) {
    if (kind === "" || judged(states, kind, dns).some(function (s) { return s !== CONFIGURED && !hasRing(s) })) return ""
    return kind === "sign-in" ? "Sign-in needed" : "No internet"
}
// Why, in the open pill. "Offline" is all three: no internet, a sign-in page nobody has seen yet, or a
// network that blocks our DNS server.
function netNote(kind, dns) {
    var waits = dnsWaits(kind, dns)
    return kind === "no-network" ? "This computer is not connected to a network."
         : kind === "no-internet" ? "This network has no internet, needs a sign-in page, or blocks the DNS server Nizho uses. Encrypted DNS can't be checked."
         : kind === "sign-in" ? "This network wants you to sign in on a web page." + (waits ? " Until then encrypted DNS can't be checked." : "")
         : ""
}
// The settings beside that: "The other 5 settings are in place.", "Of the 6 settings, 5 are in place, 1 changed."
function restWords(states, kind, dns) {
    var waits = dnsWaits(kind, dns)
    var rest = states.filter(function (s, i) { return !(waits && ROWS[i].id === "dns") })
    var n = count(rest, function (s) { return s === CONFIGURED })
    if (n === rest.length) return (waits ? "The other " : "All ") + n + " settings are in place."
    var changed = count(rest, isChanged), decide = count(rest, function (s) { return s === MISSING })
    return "Of the " + (waits ? "other " : "") + rest.length + " settings, " + n + (n === 1 ? " is" : " are") + " in place"
         + (changed ? ", " + changed + " changed" : "") + (decide ? ", " + decide + " to decide" : "") + "."
}

// busctl --json=short prints one {"type":..,"data":..} document per property, in the order asked.
function parse(output, props) {
    var lines = String(output).split("\n").filter(function (l) { return l.trim().length > 0 })
    if (lines.length < props.length) return null
    var out = {}
    for (var i = 0; i < props.length; i++) {
        try { out[props[i]] = JSON.parse(lines[i]).data } catch (e) { return null }
    }
    return out
}

// The same map from a D-Bus property read; null if any asked-for property is missing.
function fromProps(map, props) {
    if (!map) return null
    var out = {}
    for (var i = 0; i < props.length; i++) {
        var v = map[props[i]]
        if (v === undefined || v === null) return null
        if (typeof v === "object" && v.value !== undefined) v = v.value  // strings/numbers arrive wrapped
        out[props[i]] = v
    }
    return out
}

function ago(secs) {
    secs = Math.round(secs)
    if (secs < 5) return "just now"
    if (secs < 90) return secs + " seconds ago"
    var m = Math.round(secs / 60)
    if (m < 90) return m + (m === 1 ? " minute ago" : " minutes ago")
    var h = Math.round(m / 60)
    return h + (h === 1 ? " hour ago" : " hours ago")
}
