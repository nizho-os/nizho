.pragma library
// Which icon the bar button and the menu show for each state. No words here (they need i18n).

// An icon by its theme name only: Kirigami.Icon loads an address or a path it is given, so one an app
// sent is never passed on.
function themeIcon(name) { return /^[A-Za-z0-9._+-]+$/.test(name || "") ? String(name) : "" }

function wifiBars(strength) { return strength > 66 ? "wifi-high" : strength > 33 ? "wifi-medium" : "wifi-low" }

// `net` is backend/Network.qml, or null when it could not load.
function network(net) {
    if (!net) return "wifi-x"
    if (net.wired) return "network"
    if (!net.hasWifi) return net.hasWired ? "network" : "wifi-x"
    if (!net.wifiOn) return "wifi-slash"
    return net.wifiName === "" ? "wifi-x" : wifiBars(net.strength)
}

function sound(snd) {
    if (!snd || !snd.hasOutput || snd.muted || snd.percent === 0) return "speaker-x"
    return snd.percent < 50 ? "speaker-low" : "speaker-high"
}

var LOW = 20   // percent: from here down the battery is marked and the bar shows the number

function low(bat) { return !!bat && bat.present && !bat.charging && !bat.pluggedIn && bat.percent <= LOW }

function battery(bat) {
    if (bat.charging) return "battery-charging"
    if (bat.percent <= 7) return "battery-warning"
    if (bat.percent <= LOW) return "battery-low"
    return bat.percent <= 55 ? "battery-medium" : "battery-high"
}

// Milliseconds -> [hours, minutes]; null when there is no estimate.
function duration(ms) {
    var minutes = Math.round(ms / 60000)
    return minutes > 0 ? [Math.floor(minutes / 60), minutes % 60] : null
}

// Bytes a second -> "1.2 MB/s" or "80 KB/s".
function rate(bytes) {
    return bytes >= 1000000 ? (bytes / 1000000).toFixed(1) + " MB/s" : Math.round(bytes / 1000) + " KB/s"
}
