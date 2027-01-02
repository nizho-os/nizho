import QtQuick
import QtTest
import "../qml/looks/nizho"

// The System page: the words of the battery, its hours, the two sliders, the memory. The readers of the menu are
// the real ones, Plasma's parts under them are stand-ins (scripts/qml/fakes).
TestCase {
    id: tc
    name: "System"
    visible: true
    when: windowShown
    width: 948; height: 372

    Look { id: lk }
    readonly property double noon: Date.now()
    QtObject {
        id: numbers
        property double memoryTotal: 8.2e9
        property double memoryUsed: 3.14e9
        property var apps: [{ name: "Firefox", icon: "", bytes: 1.2e9 }, { name: "<b>Code</b>", icon: "", bytes: 0.8e9 }, { name: "GIMP", icon: "", bytes: 0.6e9 }]
        property var charge: []
        property var calls: []
        property real cpu: 0.124
        property real netRate: 1.44e6
        property var cpuLine: []
        property var netLine: []
        function look(on) { calls.push(on) }
    }
    QtObject {
        id: stand
        readonly property var look: lk
        property real room: 2560
        readonly property var geo: lk.geoFor(room).page
        property real dpr: 1
        property bool wantOpen: true
        property bool keyboardUsed: false
        property int overControls: 0
        property bool barButton: false
        property var media: QtObject { property bool hidden: false; property string hiddenWhy: "" }
        property var computer: numbers
        readonly property var host: ({ menuDir: Qt.resolvedUrl("../../plasma-quicksettings/contents/ui") })
    }
    Component { id: pageC; SystemPage { shell: stand } }
    property var page
    property var sys

    function init() {
        stand.dpr = 1; stand.room = 2560; stand.keyboardUsed = false; stand.wantOpen = true; numbers.calls = []; numbers.charge = []
        make()
    }
    function make() {
        page = createTemporaryObject(pageC, tc)
        sys = find(page, function (c) { return c.batteryIcon !== undefined })[0]
    }
    function find(item, test, out) {
        out = out || []
        for (var i = 0; i < item.children.length; i++) { var c = item.children[i]; if (test(c)) out.push(c); find(c, test, out) }
        return out
    }
    function words() { return find(page, function (c) { return c.textFormat !== undefined && c.visible && c.text !== "" }) }
    function says(t) { return words().filter(function (w) { return w.text === t })[0] }
    function sliders() { return find(page, function (c) { return c.most !== undefined && c.faint !== undefined && c.visible }) }
    function day() { return find(page, function (c) { return c.pieces !== undefined })[0] }

    function test_battery_words_data() {
        return [
            { tag: "in use", state: { percent: 74, charging: false, pluggedIn: false, full: false, remaining: 185 * 60000 }, note: "About 3 h 5 min left" },
            { tag: "charging", state: { percent: 74, charging: true, pluggedIn: true, full: false, remaining: 40 * 60000 }, note: "Charging, full in about 40 min" },
            { tag: "charging, no estimate", state: { percent: 74, charging: true, pluggedIn: true, full: false, remaining: 0 }, note: "Charging" },
            { tag: "held", state: { percent: 80, charging: false, pluggedIn: true, full: false, remaining: 0 }, note: "Plugged in, not charging" },
            { tag: "full", state: { percent: 100, charging: false, pluggedIn: true, full: true, remaining: 0 }, note: "Full" },
            { tag: "nothing known", state: { percent: 74, charging: false, pluggedIn: false, full: false, remaining: 0 }, note: "On battery" }
        ]
    }
    function test_battery_words(data) {
        compare(page.batteryNote(data.state, sys.menu.duration(data.state.remaining)), data.note)
    }

    // six hours in use, a hole of one hour, charging since a while ago
    function test_the_hours() {
        var h = 3600000, n = Date.now(), list = []
        for (var i = 0; i <= 36; i++) list.push({ t: n - 8 * h + i * h / 6, level: 96 - i, charging: false })
        for (i = 0; i < 6; i++) list.push({ t: n - h + i * h / 6, level: 58 + 2 * i, charging: true })
        numbers.charge = list
        make()
        var d = day(), p = d.pieces
        compare(p.map(function (x) { return (x.hole ? "hole" : x.charging ? "charging" : "used") }).join(), "used,hole,charging,used")   // the stand-in is not charging now
        compare(p[0].points[0].x, 24)
        verify(p.every(function (x, i) { return !i || Math.abs(x.points[0].x - p[i - 1].points[p[i - 1].points.length - 1].x) < 0.01 }), "no gap between the pieces")
        var last = p[p.length - 1].points; compare(last[last.length - 1].x, d.end)
        verify(d.marks.length >= 3 && d.marks.length <= 4, d.marks.length + " hours are named")
        verify(says("Now") && !says("No battery record yet"))
        // half an hour of record: the axis is one hour, the line starts where the record does
        numbers.charge = [{ t: n - h / 2, level: 80, charging: false }]
        make()
        verify(Math.abs(day().pieces[0].points[0].x - (24 + (day().end - 24) / 2)) < 2)
        numbers.charge = []
        make()
        verify(says("No battery record yet") && find(day(), function (c) { return c.text === "Now" && c.visible }).length === 0)
    }

    // as light as drawn: a line that only divides is lk.hair, and over the filled hours it still shows
    function test_the_dividing_lines() {
        var lines = find(page, function (c) { return c.visible && c.border !== undefined && c.height === 1 && c.width > 150 && !Qt.colorEqual(c.color, lk.rail) })
        verify(lines.length >= 4, lines.length)
        lines.forEach(function (l) {
            var over = Qt.tint(lk.face, l.color)
            verify(Math.abs(over.r - lk.hair.r) < 0.005 && Math.abs(over.g - lk.hair.g) < 0.005 && Math.abs(over.b - lk.hair.b) < 0.005, l.color + " on the panel, drawn " + lk.hair)
        })
    }
    function test_sliders() {
        var two = sliders()
        compare(two.map(function (s) { return s.y + " " + s.height + " " + s.width }).join(), "24 40 220,72 40 220")
        compare(two[0].label, "Volume")
        var before = sys.sound.percent
        mouseClick(two[0], 110, 20)
        compare(sys.sound.percent, 50)
        mousePress(two[0], 110, 20); mouseMove(two[0], 176, 20); compare(sys.sound.percent, 80); mouseMove(two[0], 400, 20); compare(sys.sound.percent, 100); mouseRelease(two[0], 400, 20)
        verify(!stand.keyboardUsed)
        keyClick(Qt.Key_Left); compare(sys.sound.percent, 95); verify(stand.keyboardUsed)
        keyClick(Qt.Key_Tab); verify(two[1].activeFocus)
        mouseClick(two[1], 0, 20)
        verify(page.screen.percent >= 1, "the screen never goes dark: " + page.screen.percent)
        compare(two[0].Accessible.role, Accessible.Slider)
        verify(/^Volume, 95 percent/.test(two[0].Accessible.name), two[0].Accessible.name)
        sys.sound.setPercent(before)
    }

    function test_memory() {
        verify(says("3.1 of 8.2 GB"))
        verify(says("1.2 GB") && says("0.8 GB") && says("0.6 GB"))
        var bars = find(page, function (c) { return c.height === 6 && c.border !== undefined })
        compare(bars.map(function (b) { return b.width }).join(), "108,72,54")
        verify(words().every(function (w) { return w.textFormat === Text.PlainText }))
        numbers.memoryTotal = 0
        verify(!words().some(function (w) { return / of /.test(w.text) }), "not known: not told")
        numbers.memoryTotal = 8.2e9
    }

    // The number comes first; the line only when there are five seconds of it, growing from the right.
    function test_processor_and_network() {
        verify(says("12") && says("%")); verify(says("\u2193 1.4") && says("MB/s"))
        var g = find(page, function (c) { return c.seconds === 30 })
        compare(g.length, 2); compare(g[0].points.length, 0)
        numbers.cpuLine = [0.1, 0.2, 0.3, 0.2, 0.1]; compare(g[0].points.length, 0, "four seconds")
        numbers.cpuLine = [0.1, 0.2, 0.3, 0.2, 0.1, 1]; compare(g[0].points.length, 6)
        fuzzyCompare(g[0].points[0].x, 220 * 25 / 30, 1e-6); compare(g[0].points[5].x, 220); compare(g[0].points[5].y, 1)
        var many = []; for (var i = 0; i < 31; i++) many.push(i / 30)
        numbers.cpuLine = many; compare(g[0].points[0].x, 0); compare(g[0].points[0].y, g[0].base - 1)
        numbers.netLine = [0, 0, 0, 0, 0, 5e4]; fuzzyCompare(g[1].points[5].y, g[1].base - 1 - (g[1].base - 2) / 2, 1e-6)
        compare(page.speed(999), [1, "kB/s"]); compare(page.speed(0), [0, "kB/s"])
        numbers.cpu = -1; numbers.netRate = -1
        verify(!says("%") && !says("MB/s"), "not known yet: no number, and no 0")
        verify(!words().some(function (w) { return /easuring/.test(w.text) }))
        numbers.cpu = 0.124; numbers.netRate = 1.44e6; numbers.cpuLine = []; numbers.netLine = []
    }
    // Without a battery its place is not left empty.
    function test_no_battery() {
        var was = sys.battery.present
        sys.battery.model.hasInternalBatteries = false
        verify(!says("100 %") && !says("Now") || find(day(), function (c) { return c.visible && c.text === "Now" }).length === 0)
        var cpu = says("CPU"), slider = sliders()[0], g = find(page, function (c) { return c.seconds === 30 })
        compare(cpu.mapToItem(page, 0, 0).x, 24); compare(g[0].width, 424)
        compare(slider.mapToItem(page, 0, 0).x, 472); compare(slider.width, 424)
        stand.room = 640; compare(cpu.mapToItem(page, 0, 0).x, 24); fuzzyCompare(slider.mapToItem(page, 0, 0).x + slider.width, page.width - 24, 1)
        sys.battery.model.hasInternalBatteries = was
    }
    // Most computers without a battery cannot set the brightness: the volume alone stands in the middle above the line.
    function test_volume_alone() {
        var loader = find(page, function (c) { return c.item !== undefined && c.item === page.screen })[0], was = loader.source
        loader.source = ""
        compare(sliders().length, 1); compare(sliders()[0].label, "Volume"); compare(sliders()[0].y, 48); compare(sliders()[0].height, 40)
        verify(says("Memory").y === 140)
    }
    function test_the_network_name() {
        var was = sys.net.wifiName, cable = sys.net.wired
        sys.net.wired = false; sys.net.wifiName = "<b>Tea room</b>"
        verify(says("<b>Tea room</b>"))
        stand.media.hidden = true; verify(says("Wi-Fi") && !says("<b>Tea room</b>"), "not while the screen is shared"); stand.media.hidden = false
        sys.net.wired = true; verify(says("Cable"))
        sys.net.wired = false; sys.net.wifiName = ""; verify(says(sys.networkNote) && !says("MB/s"))
        compare(dashes().length, 0, "not in the first moment"); tryVerify(function () { return dashes().length === 1 }, 2000, "no connection: an empty place")
        compare(find(page, function (c) { return c.seconds === 30 && c.visible }).length, 1)
        sys.net.wifiName = "Tea room"; compare(dashes().length, 0)
        sys.net.wifiName = was; sys.net.wired = cable
    }
    // a record that has only just begun says since when; a longer one has the times alone
    function test_the_first_hour() {
        var n = Date.now(), said = function () { return words().filter(function (w) { return /^Since /.test(w.text) }) }
        numbers.charge = [{ t: n - 50 * 60000, level: 60, charging: false }, { t: n - 20 * 60000, level: 52, charging: false }]
        make(); compare(said().length, 1); compare(said()[0].text, "Since " + new Date(n - 50 * 60000).toLocaleTimeString(Qt.locale(), Locale.ShortFormat))
        var from = said()[0].x + said()[0].width; words().filter(function (w) { return /^\d+:\d\d/.test(w.text) && w.y > 250 }).forEach(function (w) { verify(w.x > from + 8, w.text + " beside Since") })
        numbers.charge = [{ t: n - 6 * 3600000, level: 90, charging: false }, { t: n - 60000, level: 52, charging: false }]
        make(); compare(said().length, 0)
    }
    function test_a_small_app() {
        var was = numbers.apps; numbers.apps = [{ name: "A", icon: "", bytes: 0.8e9 }, { name: "B", icon: "", bytes: 34e6 }]; make()
        verify(says("0.8 GB") && says("34 MB"), "never 0.0 GB"); numbers.apps = was
    }
    function dashes() { return find(page, function (c) { return c.gap !== undefined && c.dash !== undefined && c.visible }) }
    function test_far_readings_are_dashed() {
        var n = Date.now(), m = 60000
        numbers.charge = [{ t: n - 120 * m, level: 90, charging: false }, { t: n - 91 * m, level: 88, charging: false }, { t: n - 60 * m, level: 80, charging: false }, { t: n - 5 * m, level: 79, charging: false }]
        make()
        compare(day().pieces.map(function (x) { return x.hole }).join(), "false,true,false")
    }

    function test_read_only_while_it_is_there() {
        compare(numbers.calls.join(), "true")
        page.destroy()
        tryVerify(function () { return numbers.calls.join() === "true,false" })
    }

    function test_keyboard_starts_on_a_slider() {
        verify(page.focusFirst())
        verify(sliders()[0].activeFocus)
    }

    function test_places_data() { var out = []; [2560, 640].forEach(function (r) { [1, 1.25, 1.5, 1.75, 2].forEach(function (d) { out.push({ tag: r + " at " + d, room: r, dpr: d }) }) }); return out }
    function test_places(data) {
        stand.room = data.room; stand.dpr = data.dpr
        numbers.charge = [{ t: Date.now() - 3 * 3600000, level: 90, charging: false }]
        make()
        find(page, function (c) { return c.visible && c.width > 0 && c.border !== undefined && c.border.width === 0 || c.textFormat !== undefined && c.visible }).forEach(function (c) {
            var v = c.mapToItem(page, 0, 0), k = data.dpr
            if (c.height > 1 / k + 0.01) verify(Math.abs(v.x * k - Math.round(v.x * k)) < 1e-6 && Math.abs(v.y * k - Math.round(v.y * k)) < 1e-6, c + " " + v)
            verify(v.x >= -0.01 && v.x + c.width <= page.width + 0.01 && v.y >= 0 && v.y + c.height <= page.height + 0.01, c + " " + (c.text || "") + " sticks out " + v + " " + c.width)
        })
    }
    function test_app_names_while_shared() {
        var apps = function () { return find(page, function (c) { return c.Accessible.role === Accessible.StaticText && / GB$/.test(c.Accessible.name) }).map(function (c) { return c.Accessible.name }).join("|") }
        stand.media.hidden = true; verify(apps().indexOf("Firefox") === 0, "the user's choice")
        var was = lk.hideApps; lk.hideApps = { home: true, system: true }; compare(apps(), "An app, 1.2 GB|An app, 0.8 GB|An app, 0.6 GB"); lk.hideApps = was; stand.media.hidden = false
    }
}
