.pragma library
// The four switches of the Dot toggles tile: which are available, on or off, their words and the focus moves between
// them. Pure functions so they can be tested without Plasma. A switch that was not read (a value that is not a boolean)
// is "na": the tile never guesses a state. `i18n` is Plasma's translation function; tests pass a stand-in.

// Grid order: Wi-Fi, Do Not Disturb (moon), Night Light (sun), microphone.
var ids = ["wifi", "dnd", "night", "mic"]

function mode(available, on) {
    if (available !== true || typeof on !== "boolean")
        return "na"
    return on ? "on" : "off"
}

// `s` has, for each id, {available, on} as read from the system.
function items(s, i18n) {
    var out = []
    var wifi = s.wifi || {}, dnd = s.dnd || {}, night = s.night || {}, mic = s.mic || {}
    out.push({ id: "wifi", icon: "wifi", mode: mode(wifi.available, wifi.on),
               name: i18n("Wi-Fi"),
               description: mode(wifi.available, wifi.on) === "na" ? i18n("Not available: no Wi-Fi adapter, or Wi-Fi is switched off by a hardware switch") : "" })
    out.push({ id: "dnd", icon: "moon", mode: mode(dnd.available, dnd.on),
               name: i18n("Do Not Disturb"),
               description: mode(dnd.available, dnd.on) === "na" ? i18n("Not available") : "" })
    out.push({ id: "night", icon: "sun", mode: mode(night.available, night.on),
               name: i18n("Night Light"),
               description: mode(night.available, night.on) === "na" ? i18n("Not available: Night Light is switched off in System Settings") : "" })
    // The microphone square is on when the microphone is muted, and then shows the crossed-out icon.
    var micMode = mode(mic.available, mic.on)
    out.push({ id: "mic", icon: micMode === "on" ? "mic-off" : "mic", mode: micMode,
               name: i18n("Mute the default microphone"),
               description: micMode === "na" ? i18n("Not available: no default microphone found") : "" })
    return out
}

// The square focus moves to from `index` for a step (dx, dy) on the 2 x 2 grid, skipping squares that are not
// available; stays where it is when there is none in that direction.
function neighbour(list, index, dx, dy) {
    var col = index % 2, row = Math.floor(index / 2)
    for (;;) {
        col += dx
        row += dy
        if (col < 0 || col > 1 || row < 0 || row > 1)
            return index
        var i = row * 2 + col
        if (list[i].mode !== "na")
            return i
    }
}

// The first square that can take focus, or -1.
function first(list) {
    for (var i = 0; i < list.length; i++)
        if (list[i].mode !== "na")
            return i
    return -1
}

function tileName(i18n) { return i18n("Quick switches") }
