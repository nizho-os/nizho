import QtQuick
import QtTest
import "../qml/looks/nizho"

// Home: the time and the week, the controls that stand for the top bar, what is left out on a computer that has no
// part for it, and what is not named while the screen is shared. menu/ stands in for quick settings' readers.
TestCase {
    id: tc
    name: "Home"
    visible: true
    when: windowShown
    width: 948; height: 372

    Look { id: lk }
    Player { id: player; property var uses: undefined }
    QtObject {
        id: clockwork
        property bool running: false
        property bool paused: false
        property bool failed: false
        property int length: 1500
        property double end: 0
        property int rest: 0
        signal changed()
        function left() { return paused ? rest : running ? Math.max(0, Math.ceil((end - Date.now()) / 1000)) : 0 }
        function start(s) { length = s; end = Date.now() + s * 1000; running = true; paused = false; changed() }
        function pause() { rest = left(); running = false; paused = true; changed() }
        function resume() { end = Date.now() + rest * 1000; paused = false; running = true; changed() }
        function stop() { running = false; paused = false; changed() }
    }
    QtObject { id: copied; property var last: ({}); property bool homeOpen: false }
    Stand { id: stand; look: lk; media: player; countdown: clockwork; clips: copied }
    Component { id: frameC; Frame { shell: stand } }
    property var frame

    function init() {
        failOnWarning(/TypeError|ReferenceError|Binding loop/)
        player.available = false; player.hidden = false; player.hiddenWhy = ""; player.uses = undefined; player.title = "La mer"
        clockwork.running = false; clockwork.paused = false; clockwork.length = 1500; copied.last = {}; copied.homeOpen = false
        stand.dpr = 1; stand.room = 1920; stand.reduced = true; stand.openPage = 0; stand.calls = []; stand.keyboardUsed = false; stand.barButton = false
        stand.host = { homeClipboard: false, menuDir: Qt.resolvedUrl("menu"), open: function (w) { stand.calls.push("open " + w) }, keepBar: function () {} }
        frame = show()
    }
    function cleanup() { if (frame) frame.destroy(); frame = null; wait(1); compare(copied.homeOpen, false, "let go when Home goes") }
    function show() {
        stand.tab()
        var f = createTemporaryObject(frameC, tc, { width: 948, height: 372 })
        stand.open()
        wait(30)
        return f
    }
    function find(item, test, out) {
        out = out || []
        for (var i = 0; i < item.children.length; i++) { var c = item.children[i]; if (test(c)) out.push(c); find(c, test, out) }
        return out
    }
    function shows(c) { for (; c && c !== frame; c = c.parent) if (!c.visible || c.opacity < 0.01) return false; return true }
    function texts() { return find(frame, function (c) { return c.textFormat !== undefined && c.text !== "" && shows(c) }) }
    function words() { return texts().map(function (c) { return c.text }).join("|") }
    function has(text) { return texts().some(function (c) { return c.text === text }) }
    function buttons() { return find(frame, function (c) { return (c.label !== undefined && c.activated !== undefined || c.lit !== undefined) && shows(c) }) }
    function labels() { return buttons().map(function (b) { return b.label !== undefined ? b.label : b.Accessible.name }) }
    function button(start) { return buttons().filter(function (b) { return String(b.label !== undefined ? b.label : b.Accessible.name).indexOf(start) === 0 })[0] }
    function press(start) { var b = button(start); verify(b, start + " in " + labels()); mouseClick(b, b.width / 2, b.height / 2) }
    function info() { return find(frame, function (c) { return c.netNote !== undefined })[0] }
    function controls() { return find(frame, function (c) { return c.tileW !== undefined })[0] }
    function clock() { return find(frame, function (c) { return c.week !== undefined && c.room !== undefined && c.clock !== undefined })[0].clock }
    function cover() { return find(frame, function (c) { return c.tileShown !== undefined })[0] }

    function test_idle() {
        verify(has("Wi-Fi") && has("Home Wi-Fi") && has("Bluetooth") && has("Off") && has("74 %") && has("About 3 h 10 min left") && has("25 min") && has("Start timer"), words())
        verify(!has("Notifications") && !has("0") && !button("Notifications"), "a number nobody told is not shown, and not as 0: " + words())
        verify(!cover() || !shows(cover()), "no picture")
        compare(controls().width, 448)
        var on = button("Wi-Fi, on"); verify(on.on && on.Accessible.checked)
        press("Wi-Fi, on"); compare(info().net.calls.join(), "false"); verify(has("Off")); press("Wi-Fi, off"); verify(has("Home Wi-Fi"))
        press("Bluetooth, off"); compare(info().bt.calls.join(), "true"); verify(has("On, no device"))
        info().bt.connected = 1; info().bt.deviceName = "Headphones"; verify(has("Headphones"))
        press("Wi-Fi in Settings"); compare(stand.calls.join(), "open Wi-Fi,close")
        stand.calls = []; press("Bluetooth in Settings"); compare(stand.calls.join(), "open Bluetooth,close")
        press("Battery"); compare(stand.openPage, 5)
    }
    // `extra` on top of what every test's host has
    function host(extra) { stand.host = Object.assign({ homeClipboard: false, menuDir: Qt.resolvedUrl("menu"), open: function (w) { stand.calls.push("open " + w) }, keepBar: function () {}, showNotes: function (w) { stand.calls.push("notes") } }, extra); wait(30) }
    function near(item, x, what) { fuzzyCompare(item.mapToItem(controls(), 0, 0).x, x, 0.51, what) }
    function cut() { return texts().filter(function (t) { return t.truncated }).map(function (t) { return t.text }).join("|") }
    function word(text) { return find(player.available ? frame : controls(), function (c) { return c.textFormat !== undefined && shows(c) }).filter(function (t) { return t.text === text })[0] }
    // what is drawn in the row must not run into the next thing: [left, right] of the words and signs below the line
    function apart(root) {
        var o = root.mapToItem(frame, 0, 0), all = find(root, function (c) { return shows(c) && (c.textFormat !== undefined && c.text !== "" || c.lit !== undefined || c.path !== undefined && c.size !== undefined) })
            .map(function (c) { var v = c.mapToItem(frame, 0, 0); return { n: c.text || c.path && "sign" || "dial", l: v.x, r: v.x + (c.contentWidth || c.width), t: v.y, b: v.y + c.height } }).filter(function (c) { return c.t >= o.y + 216 })
        for (var i = 0; i < all.length; i++) for (var j = i + 1; j < all.length; j++) {
            var a = all[i], b = all[j]
            verify(a.r <= b.l + 0.5 || b.r <= a.l + 0.5 || a.b <= b.t + 6 || b.b <= a.t + 6 || a.n === "sign" && b.n === "dial" || a.n === "dial" && b.n === "sign", "\"" + a.n + "\" runs into \"" + b.n + "\"")
        }
    }
    function test_notifications() {
        host({ notes: 3 })
        verify(has("3") && has("Notifications"), words())
        near(word("Notifications"), 372, "where the drawing has them"); near(word("3"), 372)
        // the estimate is longer than in the drawing: all of it is there, and it touches nothing
        verify(has("About 3 h 10 min left")); compare(cut(), ""); apart(controls())
        press("Notifications, 3 new"); compare(stand.calls.join(), "notes,close"); stand.calls = []; stand.openPage = 0
        host({ notes: 1 }); verify(has("1") && has("Notification") && !has("Notifications"), words())
        host({ notes: 0 }); verify(has("0") && has("Notifications") && button("Notifications, none new"), "none is a number too when it is known: " + labels())
        host({ notes: 240 }); verify(has("99+") && button("Notifications, 240 new"), words()); compare(cut(), "")
        host({ notes: -1 }); verify(!has("Notifications") && !has("-1") && !has("0"), words())
        near(word("Start timer"), 244 + 56, "the row as it is without them")
    }
    function test_notifications_beside_every_battery_text() {
        host({ notes: 12 })
        var b = info().sys.battery
        ;[[true, 1430, "Full in about 23 h 50 min"], [true, 40, "Full in about 40 min"], [false, 190, "About 3 h 10 min left"], [false, 1430, "About 23 h 50 min left"]].forEach(function (k) {
            b.charging = k[0]; b.remaining = k[1] * 60000; wait(20)
            verify(has(k[2]) && has("12") && has("Notifications"), words()); compare(cut(), ""); apart(controls())
            clockwork.running = true; clockwork.end = Date.now() + 900000; clockwork.changed(); wait(20); compare(cut(), ""); apart(controls())
            clockwork.running = false; clockwork.changed()
        })
        b.charging = false; b.remaining = 190 * 60000
    }
    function test_notifications_without_a_battery() {
        host({ notes: 3 }); info().sys.battery.present = false; press("Start the timer"); wait(20)
        near(button("Stop the timer"), 164); near(word("Notifications"), 292); compare(cut(), ""); apart(controls())
        verify(!button("Timer page"), "the arrow belongs to the last thing in the row")
    }
    function test_notifications_with_a_song() {
        host({ notes: 3 }); player.available = true; wait(30)
        var side = find(frame, function (c) { return c.running !== undefined && c.textX !== undefined })[0], y = function (t) { return word(t).mapToItem(side, 0, word(t).height / 2).y }
        fuzzyCompare(y("74 %"), 241, 0.6); fuzzyCompare(y("3"), 263, 0.6, "the bell stands under the battery")
        press("Notifications, 3 new"); compare(stand.calls.join(), "notes,close"); stand.calls = []; stand.openPage = 0
        press("Start the timer"); wait(20); verify(has("3") && has("74 %") && has("25:00"), words()); apart(side)
        var inside = function (t) { var w = word(t); return w.mapToItem(side, 0, 0).x + w.contentWidth <= side.width + 10 }
        info().sys.battery.percent = 100; clockwork.length = 5400; clockwork.end = Date.now() + 5400000; clockwork.changed(); wait(20)
        verify(inside("100 %") && inside("1:30:00"), "long ones are whole and stay in the panel: " + words()); compare(cut(), ""); apart(side)
        info().sys.battery.percent = 74
        info().sys.battery.present = false; wait(20); verify(has("3") && has("1:30:00")); apart(side)
        host({}); verify(!word("3") && !word("0"), words())
    }
    // four things: battery and bell stand over each other, as they do beside a song
    function test_notifications_and_the_copied_item() {
        copied.last = { id: "a", kind: "text", text: "a note", when: Date.now() - 130000 }
        host({ notes: 3, homeClipboard: true })
        verify(has("3") && has("74 %") && has("25 min") && has("a note"), words()); compare(cut(), ""); apart(controls())
        press("Notifications, 3 new"); compare(stand.calls.join(), "notes,close"); stand.calls = []; stand.openPage = 0
        info().sys.battery.present = false; wait(20)
        verify(has("3") && has("Notifications") && has("25 min") && has("a note"), words()); compare(cut(), ""); apart(controls())
        info().sys.battery.present = true; host({ homeClipboard: true })
        verify(has("74 %") && has("25 min") && has("a note") && !has("Notifications"), words()); compare(cut(), ""); apart(controls())
    }
    function test_the_sign_for_a_shared_screen_is_orange() {
        var sign = function () { return find(frame, function (c) { return c.path !== undefined && c.size === 18 && shows(c) && c.parent.words !== undefined })[0] }
        player.hidden = true; player.hiddenWhy = "shared"; verify(has("The screen is shared or recorded")); compare(String(sign().color), String(lk.live))
        player.hidden = false; player.hiddenWhy = ""
        player.uses = { since: 5, uses: [{ kind: "microphone", name: "Firefox", from: 6, to: 0 }], unchecked: [] }; compare(String(sign().color), String(lk.live))
        lk.window = "#f6f7f9"; compare(String(lk.live), "#a8590c"); lk.window = "#17191d"; compare(String(lk.live), "#f0a45d")
        lk.window = Qt.binding(function () { return lk.pal.window })
    }
    function test_timer() {
        press("Start the timer"); verify(clockwork.running); verify(has("of 25 min"), words()); verify(has("25:00"))
        press("Pause timer"); verify(clockwork.paused); verify(has("Paused"))
        press("Stop the timer"); verify(!clockwork.running && !clockwork.paused); verify(has("Start timer"))
        verify(!button("Stop the timer"))
        press("Timer. "); compare(stand.openPage, 2)
    }
    function test_the_sliders_stop_where_the_keys_do() {
        var bars = find(frame, function (c) { return c.most !== undefined && shows(c) })
        compare(bars.length, 2); compare(bars[0].most, 100); compare(bars[1].most, 100)
        mouseClick(bars[0], bars[0].width - 1, 20); compare(info().sys.sound.percent, 100)
        mouseClick(bars[1], 1, 20); compare(info().sys.screen.percent, 1, "never black")
    }
    function test_what_is_not_there() {
        var i = info()
        i.bt.hasAdapter = false; compare(controls().tileW, 448); verify(!has("Bluetooth")); verify(!button("Bluetooth"))
        i.net.hasWifi = false; i.net.hasWired = true; i.net.wired = true
        verify(has("Cable") && has("Connected")); verify(!button("Wi-Fi") && !button("Cable, "), "nothing to switch: " + labels())
        press("Cable in Settings"); verify(stand.calls.indexOf("open Wi-Fi") === 0)
        i.net.hasWired = false; verify(!has("Cable"))
        i.sys.battery.present = false; verify(!has("74 %")); verify(button("Timer page")); press("Timer page"); compare(stand.openPage, 2)
        stand.openPage = 0; wait(20)
        var bars = function () { return find(frame, function (c) { return c.most !== undefined && shows(c) }) }
        info().sys.screen.percent = -1; compare(bars().length, 1); compare(bars()[0].y, 128, "one alone stands in the middle")
    }
    function wifiOnPath() { info().net.canSwitch = true; info().net.wifiOn = true; var p = info().netPath; info().net.canSwitch = false; return p }
    function test_battery_times_are_said_as_estimates() {
        var b = info().sys.battery
        b.charging = true; b.remaining = 40 * 60000; compare(info().batteryNote, "Full in about 40 min")
        b.charging = false; b.remaining = 190 * 60000; compare(info().batteryNote, "About 3 h 10 min left")
        // the longest of them still fits beside the battery
        b.charging = true; b.remaining = 1430 * 60000; compare(info().batteryNote, "Full in about 23 h 50 min"); wait(50); verify(has("Full in about 23 h 50 min"), words())
        texts().forEach(function (x) { if (x.truncated !== undefined) verify(!x.truncated, "cut off: " + x.text) })
        b.charging = false; b.remaining = 190 * 60000
    }
    function test_flight_mode_and_a_switch_on_the_case() {
        info().net.wifiOn = false; info().net.airplane = true; verify(has("Airplane mode"), words())
        info().net.airplane = false; info().net.canSwitch = false; verify(has("Off by a switch")); verify(!button("Wi-Fi, "), labels())
        // allowed in the system, off on the case: the sign must not be the one for "on"
        info().net.wifiOn = true; verify(has("Off by a switch"), words()); verify(info().netPath !== "" && info().netPath !== wifiOnPath(), "the Wi-Fi sign is the crossed one")
        info().net.wifiOn = false
        info().net.canSwitch = true; info().net.wifiOn = true; info().net.wifiName = ""; info().net.wired = true; verify(has("Cable connected"))
    }
    function test_week_data() {
        return [{ tag: "monday", lang: "en_GB", names: "Mon,Tue,Wed,Thu,Fri,Sat,Sun", days: "21,22,23,24,25,26,27", time: "14:32", half: "" },
                { tag: "sunday", lang: "en_US", names: "Sun,Mon,Tue,Wed,Thu,Fri,Sat", days: "20,21,22,23,24,25,26", time: "2:32", half: "PM" },
                { tag: "german", lang: "de_DE", names: "Mo,Di,Mi,Do,Fr,Sa,So", days: "21,22,23,24,25,26,27", time: "14:32", half: "" }]
    }
    function test_week(data) {
        var c = clock(); c.lang = Qt.locale(data.lang); c.now = new Date(2026, 11, 26, 14, 32)
        compare(c.week.map(function (d) { return d.name }).join(), data.names)
        compare(c.week.map(function (d) { return d.number }).join(), data.days)
        compare(c.week.filter(function (d) { return d.today }).map(function (d) { return d.number }).join(), "26")
        compare(c.figures, data.time); compare(c.half, data.half)
        verify(has(data.time), words())
        var big = texts().filter(function (t) { return t.text === data.time })[0]
        verify(big.mapToItem(controls(), big.width, 0).x < -16, "clear of the controls")
    }
    function test_names_are_hidden_while_shared() {
        info().bt.on = true; info().bt.connected = 1; info().bt.deviceName = "Secret phones"; info().net.wifiName = "Secret net"
        copied.last = { id: "a", kind: "text", text: "Secret copy", when: Date.now() }
        player.hidden = true; player.hiddenWhy = "shared"
        verify(words().indexOf("Secret") < 0, words()); verify(has("Connected") && has("1 device") && has("The screen is shared or recorded"), words())
        verify(labels().join().indexOf("Secret") < 0, labels())
    }
    function test_shared_with_a_song() {
        player.available = true; player.hidden = true; player.hiddenWhy = "shared"; wait(30)
        verify(has("Titles and names are hidden") && has("The screen is shared or recorded") && !has("La mer") && !has("Mon"), words())
        verify(!shows(cover())); compare(controls().width, 448)
        compare(labels().filter(function (l) { return /track|Pause|Play/.test(l) }).join(), "Previous track,Pause,Next track")
    }
    function test_music() {
        player.available = true; wait(30)
        verify(has("La mer") && has("74 %") && !has("Mon") && !has("Wi-Fi"), words())
        var side = find(frame, function (c) { return c.running !== undefined && c.textX !== undefined })[0]
        compare(side.width, 204); compare(side.textX, 146)
        press("Wi-Fi, on"); compare(info().net.calls.join(), "false")
        press("Start the timer"); verify(has("25:00"), "the time left stands beside the ring: " + words())
        info().sys.battery.present = false; verify(has("25:00") && !has("74 %"))
    }
    function test_what_is_in_use() {
        verify(!button("Firefox"))
        player.uses = { since: 5, uses: [{ kind: "microphone", name: "Firefox", from: 6, to: 0 }, { kind: "camera", name: "Zoom", from: 6, to: 9 }], unchecked: [] }
        verify(has("Firefox uses the microphone"), words())
        press("Firefox uses"); compare(stand.openPage, 6); stand.openPage = 0
        player.uses = { since: 5, uses: [{ kind: "microphone", name: "Firefox", own: true, from: 6, to: 0 }], unchecked: [] }
        verify(has("The microphone is in use") && words().indexOf("Firefox") < 0, "a name the app gave itself: " + words())
        player.uses = { since: 5, uses: [{ kind: "microphone", name: "A", from: 6, to: 0 }, { kind: "camera", name: "B", from: 6, to: 0 }], unchecked: [] }
        verify(has("The camera and microphone are in use"), words())
        player.uses = { since: 5, uses: [], unchecked: [] }; verify(words().indexOf("in use") < 0 && words().indexOf("uses the") < 0)
        player.hidden = true; player.hiddenWhy = "off"; verify(has("The camera and microphone dots aren't running"), words())
    }
    function test_copied_only_when_switched_on() {
        copied.last = { id: "a", kind: "text", text: "a note", when: Date.now() - 130000 }
        verify(!has("a note")); compare(copied.homeOpen, false)
        stand.host = { homeClipboard: true, menuDir: Qt.resolvedUrl("menu") }
        compare(copied.homeOpen, true); verify(has("a note") && has("Copied 2 min ago"), words())
        verify(button("Copied 2 min ago, a note"), labels())
    }
    function test_keyboard() {
        var page = find(frame, function (c) { return c.picture !== undefined && c.veiled !== undefined })[0]
        stand.keyboardUsed = true; verify(page.focusFirst())
        var seen = []
        for (var i = 0; i < 9; i++) { var f = tc.Window.window.activeFocusItem; seen.push(f.label !== undefined ? f.label : f.Accessible.name); keyClick(Qt.Key_Tab) }
        var all = seen.join("; ")
        var want = ["Wi-Fi, on", "Wi-Fi in Settings", "Bluetooth, off", "Bluetooth in Settings", "Volume", "Brightness", "Battery", "Timer. ", "Start the timer"]
        want.forEach(function (w) { verify(all.indexOf(w) >= 0, w + " not reached: " + all) })
    }
    function test_places_data() { var out = []; [1, 1.25, 1.5, 1.75, 2].forEach(function (d) { [false, true].forEach(function (m) { out.push({ tag: d + (m ? " music" : ""), dpr: d, music: m }) }) }); return out }
    function test_places(data) {
        frame.destroy(); stand.dpr = data.dpr; player.available = data.music; frame = show()
        var k = data.dpr
        buttons().concat(find(frame, function (c) { return c.most !== undefined && shows(c) })).forEach(function (c) {
            var v = c.mapToItem(frame, 0, 0)
            ;[v.x, v.y, c.width, c.height].forEach(function (n) { verify(Math.abs(n * k - Math.round(n * k)) < 1e-6, (c.label || c) + " " + n) })
        })
    }
    // a button is painted in the panel's colour: one that sticks out would paint over the panel's edge
    function test_nothing_sticks_out() {
        [false, true].forEach(function (running) {
            clockwork.running = running; clockwork.end = Date.now() + 900000; clockwork.changed()
            var side = controls(), right = side.mapToItem(frame, side.width, 0).x
            wait(30)
            find(side, function (c) { return c.label !== undefined && c.activated !== undefined && shows(c) }).forEach(function (b) {
                verify(b.mapToItem(frame, b.width, 0).x <= right + 8, b.label + " ends at " + b.mapToItem(frame, b.width, 0).x + ", the page at " + right)
            })
        })
    }
    function test_a_narrow_screen_data() { return [{ tag: "911", room: 911 }, { tag: "720", room: 720 }] }
    function test_a_narrow_screen(data) {
        frame.destroy(); stand.room = data.room; frame = show()
        var side = controls()
        verify(side && side.width >= 290, "controls at " + data.room)
        texts().forEach(function (t) { if (t.truncated !== undefined) verify(!t.truncated, "cut off: " + t.text) })
        host({ notes: 3 }); verify(has("3") && has("74 %"), words()); compare(cut(), ""); apart(side)
        var x = side.mapToItem(frame, 0, 0).x
        find(frame, function (c) { return c.today !== undefined }).forEach(function (d) { verify(d.mapToItem(frame, d.width, 0).x <= x - 8, "the week ends before the controls") })
    }
}
