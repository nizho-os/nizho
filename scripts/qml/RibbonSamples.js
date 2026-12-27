.pragma library
// The values shown on the approved Ribbon widget stills (18 Dec 2026), one entry per widget and state.

var cities = [
    { name: "Tokyo", time: "1:11", ampm: "AM", day: "Tomorrow", difference: "3 h 30 min ahead", line: "Tomorrow, 3 h 30 min ahead" }
]
var cityList = [
    { name: "London", time: "4:11", ampm: "PM", day: "Today", difference: "5 h 30 min behind", line: "5 h 30 min behind" },
    { name: "New York", time: "11:11", ampm: "AM", day: "Today", difference: "10 h 30 min behind", line: "10 h 30 min behind" },
    cities[0]
]
var modes = [
    { id: "power-saver", name: "Power saver", icon: "leaf" },
    { id: "balanced", name: "Balanced", icon: "gauge" },
    { id: "performance", name: "Performance", icon: "lightning" }
]
var devices = [{ name: "Mouse", percent: 64 }, { name: "Headphones", percent: 40 }]

var clock = { dayName: "Friday", dateText: "18 December", longDate: "Friday, 18 December", city: "Chennai",
              timeText: "9:41", ampm: "PM" }
var analog = { hours: 21, minutes: 41, city: "Chennai", longDate: "Friday, 18 December" }

function battery(state) {
    var all = {
        on: { percent: 78, low: false, icon: "", caption: "About 3 h 40 min left" },
        est: { percent: 78, low: false, icon: "", caption: "Working out time left" },
        charging: { percent: 64, low: false, icon: "lightning", caption: "Charging" },
        low: { percent: 12, low: true, icon: "", caption: "About 25 min left" },
        full: { percent: 100, low: false, icon: "plug", caption: "Plugged in, full" },
        limit: { percent: 80, low: false, icon: "plug", caption: "Charge limit 80%" }
    }
    return all[state]
}

// A stand-in cover: a plain picture held in the URL itself.
var cover = "data:image/svg+xml;utf8," + encodeURIComponent("<svg xmlns='http://www.w3.org/2000/svg' width='256' height='256'><rect width='256' height='256' fill='#2D5560'/><circle cx='176' cy='88' r='44' fill='#E9D8A6'/><path d='M0 190L90 120L170 200L210 165L256 205V256H0Z' fill='#16333A'/></svg>")

function switches(wifi, night, failed) {
    function row(id, name, icon, on, sub) { return { id: id, name: name, icon: icon, on: on, sub: sub, available: true, failed: false } }
    var out = [
        row("wifi", "Wi-Fi", "wifi-high", wifi, wifi ? "Home" : "Off"),
        row("bluetooth", "Bluetooth", "bluetooth", false, "Off"),
        row("dnd", "Do Not Disturb", "bell-slash", false, "Off"),
        row("night", "Night light", "moon", night, night ? "On" : "Off")
    ]
    if (failed) { out[1].failed = true; out[2].available = false; out[2].sub = "Not available" }
    return out
}

function timer(phase) {
    var all = {
        idle: { phase: "idle", remaining: "25:00", frac: 1, at: "" },
        run: { phase: "run", remaining: "18:42", frac: 18.7 / 25, at: "10:00 PM" },
        pause: { phase: "pause", remaining: "18:42", frac: 18.7 / 25, at: "9:41 PM" },
        done: { phase: "done", remaining: "0:00", frac: 0, at: "9:41 PM" }
    }
    return all[phase]
}

function media(state) {
    if (state === "none")
        return { present: false }
    if (state === "shared" || state === "untold")
        return { present: true, playing: state === "shared", hiddenWhy: state === "shared" ? "shared" : "off", total: "3:40" }
    return { present: true, playing: state !== "paused", app: "Firefox", title: "Evening Walk", artist: "Lofi Room",
             art: state === "noart" ? "" : cover, elapsed: "1:12", total: "3:40", frac: 72 / 220 }
}

function privacy(state) {
    function row(kind, st, names, reported, since) { return { kind: kind, state: st || "idle", names: names || [], reported: !!reported, since: since || "" } }
    var cam = row("camera"), mic = row("microphone"), scr = row("screen")
    if (state === "cam" || state === "both")
        cam = row("camera", "use", ["Zoom"], false, "9:31 PM")
    if (state === "both")
        mic = row("microphone", "use", ["Zoom"], true)
    if (state === "recent")
        mic = row("microphone", "recent", ["Firefox"], false, "9:31 PM")
    if (state === "long") {
        cam = row("camera", "recent", ["Video Conferencing Application"], true)
        scr = row("screen", "use", ["Screen Recording Studio Pro", "Zoom"], false, "12:45 PM")
    }
    return { available: state !== "gone" && state !== "unread", running: state !== "gone", rows: [cam, mic, scr] }
}

// Every state of the widgets: [name, view file, properties].
function all() {
    var out = []
    function add(name, view, props) { out.push({ name: name, view: view, props: props }) }
    function with_(base, extra) { var r = {}; for (var k in base) r[k] = base[k]; for (var j in extra) r[j] = extra[j]; return r }
    add("clock-S", "ClockView", with_(clock, { size: "S" }))
    add("clock-S-ten", "ClockView", with_(clock, { size: "S", timeText: "10:51" }))
    add("clock-S-24", "ClockView", with_(clock, { size: "S", timeText: "22:51", ampm: "" }))
    add("clock-S-tamil", "ClockView", with_(clock, { size: "S", timeText: "10:51", ampm: "\u0bae\u0bc1\u0bb1\u0bcd\u0baa\u0b95\u0bb2\u0bcd" }))
    add("world-S-tamil", "WorldView", { size: "S", cities: [with_(cities[0], { time: "10:51", ampm: "\u0baa\u0bbf\u0bb1\u0bcd\u0baa\u0b95\u0bb2\u0bcd" })] })
    add("world-S-ten", "WorldView", { size: "S", cities: [with_(cities[0], { time: "10:51", ampm: "PM" })] })
    add("clock-M", "ClockView", with_(clock, { size: "M" }))
    add("analog-S", "AnalogView", with_(analog, { size: "S" }))
    add("analog-L", "AnalogView", with_(analog, { size: "L" }))
    add("calendar-S", "CalendarView", { size: "S" })
    add("calendar-M", "CalendarView", { size: "M" })
    add("calendar-L", "CalendarView", { size: "L" })
    add("world-S", "WorldView", { size: "S", cities: cities })
    add("world-S-none", "WorldView", { size: "S" })
    add("world-M-none", "WorldView", { size: "M" })
    add("world-M", "WorldView", { size: "M", cities: cityList })
    var states = ["on", "est", "charging", "low", "full", "limit"]
    for (var i = 0; i < states.length; i++)
        add("battery-S-" + states[i], "BatteryView", with_(battery(states[i]), { size: "S" }))
    add("battery-S-none", "BatteryView", { size: "S", hasBattery: false, caption: "No battery" })
    add("battery-M-none", "BatteryView", { size: "M", hasBattery: false, caption: "No battery" })
    add("battery-M-mouse", "BatteryView", { size: "M", hasBattery: false, caption: "No battery", devices: [devices[0]] })
    add("battery-M", "BatteryView", with_(battery("on"), { size: "M", devices: devices }))
    add("power-S", "PowerView", { size: "S", modes: modes, active: "balanced" })
    add("power-S-na", "PowerView", { size: "S", modes: modes, active: "", usable: false, notice: "Power modes not available here" })
    add("power-M", "PowerView", { size: "M", modes: modes, active: "balanced" })
    add("power-M-hot", "PowerView", { size: "M", modes: modes, active: "performance", notice: "Performance limited: running hot" })
    add("power-M-na", "PowerView", { size: "M", modes: modes, active: "", usable: false, notice: "Power modes not available here" })
    var sizes = ["S", "M"]
    for (var z = 0; z < sizes.length; z++) {
        var sz = sizes[z]
        add("toggles-" + sz, "TogglesView", { size: sz, switches: switches(true, true) })
        add("toggles-" + sz + "-failed", "TogglesView", { size: sz, switches: switches(false, false, true) })
        var phases = ["idle", "run", "pause", "done"]
        for (var p = 0; p < phases.length; p++)
            add("timer-" + sz + "-" + phases[p], "TimerView", with_(timer(phases[p]), { size: sz }))
        var plays = ["play", "paused", "noart", "none", "shared", "untold"]
        for (var m = 0; m < plays.length; m++)
            add("media-" + sz + "-" + plays[m], "MediaView", with_(media(plays[m]), { size: sz }))
        var uses = ["idle", "cam", "both", "recent", "long", "gone", "unread"]
        for (var u = 0; u < uses.length; u++)
            add("privacy-" + sz + "-" + uses[u], "PrivacyView", with_(privacy(uses[u]), { size: sz }))
    }
    return out
}
