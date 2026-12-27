.pragma library
// Which icon the bar button and the menu show for each state. No words here (they need i18n).

// An icon by its theme name only: Kirigami.Icon loads an address or a path it is given, so one an app
// sent is never passed on.
function themeIcon(name) { return /^[A-Za-z0-9._+-]+$/.test(name || "") ? String(name) : "" }

// A name from outside (a network, a device, an app) as it is shown: one line, without control characters, the
// marks that reorder the text around them and the ones that draw nothing. The two joiners stay, Indian scripts
// need them, and so does the Mongolian vowel separator, unless there is nothing for them to join; the empty
// Braille cell is a space, as in Braille. The same list as plain_text() of nizho-shell-common. Only for drawing
// and for a screen reader: whatever is joined or opened is asked for by its own name.
function plain(text) {
    var shown = String(text === undefined || text === null ? "" : text)
        .replace(/[\u0000-\u001f\u007f-\u009f\u00ad\u061c\u115f\u1160\u200b\u200e\u200f\u2028-\u202e\u2060-\u206f\u3164\ufeff\uffa0\ufff9-\ufffc]/g, "")
        .replace(/\udb40[\udc00-\udc7f]/g, "")                        // U+E0000 to U+E007F
        .replace(/\u2800/g, " ").trim()
    return shown.replace(/[\u200c\u200d\u180e]/g, "").trim() === "" ? "" : shown
}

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

// Bytes a second -> "112 MB/s", "1.2 MB/s" or "80 KB/s".
function rate(bytes) {
    if (bytes < 999500) return Math.round(bytes / 1000) + " KB/s"
    return (bytes / 1000000).toFixed(bytes < 9950000 ? 1 : 0) + " MB/s"
}

// The tallest the menu may be: the screen without the bar it hangs from, and a little free room below it.
// Screen.desktopAvailableHeight is no help: on Wayland it is the whole screen, bar included.
function tallest(screenHeight, barHeight) { return Math.max(240, Math.floor(screenHeight - barHeight - 24)) }
