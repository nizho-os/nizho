.pragma library
// The rules of quick settings' MenuText.js that Home uses, for the stand-ins beside it.
function wifiBars(s) { return s > 66 ? "wifi-high" : s > 33 ? "wifi-medium" : "wifi-low" }
function network(n) { return !n ? "wifi-x" : n.wired ? "network" : !n.hasWifi ? "network" : !n.wifiOn ? "wifi-slash" : n.wifiName === "" ? "wifi-x" : wifiBars(n.strength) }
function sound(s) { return !s || !s.hasOutput || s.muted || s.percent === 0 ? "speaker-x" : s.percent < 50 ? "speaker-low" : "speaker-high" }
function low(b) { return !!b && b.present && !b.charging && !b.pluggedIn && b.percent <= 20 }
function battery(b) { return b.charging ? "battery-charging" : b.percent <= 7 ? "battery-warning" : b.percent <= 20 ? "battery-low" : b.percent <= 55 ? "battery-medium" : "battery-high" }
function duration(ms) { var m = Math.round(ms / 60000); return m > 0 ? [Math.floor(m / 60), m % 60] : null }
