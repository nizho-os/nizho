.pragma library
// The widgets the "Add widgets" panel offers, with the sizes each one is drawn in, and the example values its
// preview shows. The clocks and the calendar show the present time instead.

function msg(s) { return s }

var widgets = [
    { plugin: "org.nizho.widget.clock", name: msg("Clock"), view: "ClockView", sizes: ["S", "M"], live: true },
    { plugin: "org.nizho.widget.analog", name: msg("Analog clock"), view: "AnalogView", sizes: ["S", "L"], live: true },
    { plugin: "org.nizho.widget.calendar", name: msg("Calendar"), view: "CalendarView", sizes: ["S", "M", "L"], live: true },
    { plugin: "org.nizho.widget.world", name: msg("World clock"), view: "WorldView", sizes: ["S", "M"] },
    { plugin: "org.nizho.widget.battery", name: msg("Battery"), view: "BatteryView", sizes: ["S", "M"] },
    { plugin: "org.nizho.widget.power", name: msg("Power mode"), view: "PowerView", sizes: ["S", "M"] },
    { plugin: "org.nizho.widget.toggles", name: msg("Quick toggles"), view: "TogglesView", sizes: ["S", "M"] },
    { plugin: "org.nizho.widget.timer", name: msg("Timer"), view: "TimerView", sizes: ["S", "M"], live: true },
    { plugin: "org.nizho.widget.media", name: msg("Media"), view: "MediaView", sizes: ["S", "M"] },
    { plugin: "org.nizho.widget.privacy", name: msg("Privacy"), view: "PrivacyView", sizes: ["S", "M"] }
]

function sizesOf(plugin) {
    for (var i = 0; i < widgets.length; i++)
        if (widgets[i].plugin === plugin)
            return widgets[i].sizes
    return []
}

// The rows whose name holds every word typed.
function find(words, tr) {
    var parts = String(words).toLowerCase().split(/\s+/).filter(function (p) { return p !== "" })
    return widgets.filter(function (w) {
        var name = String(tr(w.name)).toLowerCase()
        return parts.every(function (p) { return name.indexOf(p) >= 0 })
    })
}

var cover = "data:image/svg+xml;utf8," + encodeURIComponent("<svg xmlns='http://www.w3.org/2000/svg' width='256' height='256'><rect width='256' height='256' fill='#2D5560'/><circle cx='176' cy='88' r='44' fill='#E9D8A6'/><path d='M0 190L90 120L170 200L210 165L256 205V256H0Z' fill='#16333A'/></svg>")

// What a preview shows. now, timeText, twelveHour: the present time; locale: the desktop's; tr: the translator.
function props(view, now, timeText, twelveHour, locale, tr) {
    switch (view) {
    case "ClockView":
        return { dayName: locale.dayName(now.getDay(), 0), dateText: now.toLocaleDateString(locale, "d MMMM"),
                 longDate: now.toLocaleDateString(locale, "dddd, d MMMM"), city: "", timeText: timeText,
                 ampm: twelveHour ? now.toLocaleTimeString(locale, "AP") : "" }
    case "AnalogView":
        return { hours: now.getHours(), minutes: now.getMinutes(), city: "", longDate: now.toLocaleDateString(locale, "dddd, d MMMM") }
    case "CalendarView":
        return { date: now }
    case "WorldView":
        return { cities: [{ name: tr("Tokyo"), time: "1:11", ampm: "AM", day: tr("Tomorrow"), difference: tr("3 h 30 min ahead"), line: tr("Tomorrow, 3 h 30 min ahead") },
                          { name: tr("London"), time: "4:11", ampm: "PM", day: tr("Today"), difference: tr("5 h 30 min behind"), line: tr("5 h 30 min behind") },
                          { name: tr("New York"), time: "11:11", ampm: "AM", day: tr("Today"), difference: tr("10 h 30 min behind"), line: tr("10 h 30 min behind") }] }
    case "BatteryView":
        return { percent: 78, caption: tr("About 3 h 40 min left"), devices: [{ name: tr("Mouse"), percent: 64 }, { name: tr("Headphones"), percent: 40 }] }
    case "PowerView":
        return { modes: [{ id: "power-saver", name: tr("Power saver"), icon: "leaf" }, { id: "balanced", name: tr("Balanced"), icon: "gauge" },
                         { id: "performance", name: tr("Performance"), icon: "lightning" }], active: "balanced" }
    case "TogglesView":
        return { switches: [["wifi", tr("Wi-Fi"), "wifi-high", true, tr("Home")], ["bluetooth", tr("Bluetooth"), "bluetooth", false, tr("Off")],
                            ["dnd", tr("Do Not Disturb"), "bell-slash", false, tr("Off")], ["night", tr("Night light"), "moon", true, tr("On")]]
                 .map(function (r) { return { id: r[0], name: r[1], icon: r[2], on: r[3], sub: r[4], available: true, failed: false } }) }
    case "TimerView":
        return { phase: "idle", remaining: "25:00", frac: 1, at: "" }
    case "MediaView":
        return { present: true, playing: true, app: tr("Player"), title: tr("Track name"), artist: tr("Artist"), art: cover,
                 elapsed: "1:12", total: "3:40", frac: 72 / 220 }
    case "PrivacyView":
        return { available: true, running: true, rows: ["camera", "microphone", "screen"].map(function (k) {
            return { kind: k, state: "idle", names: [], reported: false, since: "" } }) }
    }
    return {}
}
