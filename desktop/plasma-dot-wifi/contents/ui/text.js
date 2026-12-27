.pragma library
// The words on the Dot Wi-Fi tile. Pure functions so they can be tested without Plasma. `adapter` is whether NetworkManager
// lists a Wi-Fi adapter, `enabled` whether wireless is switched on, `conn` the active wireless connection or null:
// {ssid, name, activating}. A value that is not a boolean, or that is missing, is not guessed at: the state is "unknown".
// `i18n` is Plasma's translation function; tests pass a stand-in.

// One of "unknown", "noadapter", "off", "idle" (on, not connected), "connecting", "connected".
function state(adapter, enabled, conn) {
    if (typeof adapter !== "boolean" || typeof enabled !== "boolean")
        return "unknown"
    if (!adapter)
        return "noadapter"
    if (!enabled)
        return "off"
    if (conn === null || conn === undefined)
        return "idle"
    return conn.activating === true ? "connecting" : "connected"
}

// The network's name as NetworkManager gives it: the SSID, else the connection's own name, else "".
function nameOf(conn) {
    if (!conn)
        return ""
    return conn.ssid ? conn.ssid : (conn.name ? conn.name : "")
}

// Whether the name may be shown: the person turned it on, and nothing speaks against it (`hiddenWhy` is "" then, else
// "shared", "off" or "unread").
function mayName(chosen, hiddenWhy) { return chosen === true && hiddenWhy === "" }

// The line under the icon (upper case is drawn by the label). A connected tile with the name hidden, or with no
// name to read, says CONNECTED; it never shows a made-up name.
function foot(st, conn, showName, i18n) {
    switch (st) {
    case "noadapter": return i18n("NO WI-FI ADAPTER")
    case "off": return i18n("OFF")
    case "idle": return i18n("NOT CONNECTED")
    case "connecting": return i18n("CONNECTING")
    case "connected": return (showName && nameOf(conn) !== "") ? nameOf(conn) : i18n("CONNECTED")
    }
    return i18n("UNKNOWN")
}

// The icon is the text colour only while connected.
function lit(st) { return st === "connected" }

// For a screen reader. It changes only when the connection state changes. A hidden name stays hidden here too.
function accessible(st, conn, showName, i18n) {
    switch (st) {
    case "noadapter": return i18n("Wi-Fi, no Wi-Fi adapter")
    case "off": return i18n("Wi-Fi, off")
    case "idle": return i18n("Wi-Fi, not connected")
    case "connecting": return i18n("Wi-Fi, connecting")
    case "connected": return (showName && nameOf(conn) !== "") ? i18n("Wi-Fi, connected to %1", nameOf(conn)) : i18n("Wi-Fi, connected")
    }
    return i18n("Wi-Fi, state unknown")
}
