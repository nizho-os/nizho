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
// A VPN is on and its own DNS server answers the lookups: not counted as in place, and not a fault.
var VPN_DNS = "Using the VPN's DNS"

// Turn one reported value into a state. Anything unclear is Unavailable, never Configured.
function stateOf(kind, value) {
    if (value === undefined || value === null) return UNAVAILABLE
    if (kind === "bool") return value === true ? CONFIGURED : NOT_SET
    if (kind === "dns") {
        if (value === "Encrypted") return CONFIGURED
        if (value === "Plaintext" || value === "Degraded" || value === "ForcedPlaintext" || value === "PausedForSignIn") return ATTENTION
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

// When exactly one setting is out and needs attention (a gap or a failed check), its title; otherwise "".
// Unclear or stale states never get a name: they are not known to be out.
function singleOut(states) {
    var out = -1
    for (var i = 0; i < states.length; i++) {
        if (states[i] === CONFIGURED) continue
        if (out >= 0) return ""
        out = i
    }
    return out >= 0 && states[out] === NOT_SET ? ROWS[out].title : ""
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
