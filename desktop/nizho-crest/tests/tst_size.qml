import QtQuick
import QtTest
import "../qml/Contour.js" as C
import "../qml/looks/nizho"
import "../qml/looks/nizho/Icons.js" as Icons

// How large the open panel is on a screen: as drawn (920 x 352) or 11/12 of that. In the smaller one everything is
// still sharp (whole device pixels, no text under 11 px) and a click, a drag and the ring are where they are seen.
TestCase {
    id: tc
    name: "Size"
    visible: true
    when: windowShown
    width: 948; height: 372

    Look { id: lk }
    Player { id: player; property var uses: undefined; property real sought: -1; function seek(us) { sought = us } }
    QtObject { id: clockwork; property bool running: false; property bool paused: false; property bool failed: false; property int length: 1500; property int rest: 0; signal changed(); function left() { return 0 } function start(s) {} function stop() {} }
    QtObject { id: copied; property bool active; property bool homeOpen; property var last: ({}); property string why; signal picked(); property var items: [{ id: "t", kind: "text", text: "Same room.", body: "Same room.", more: false, code: false, when: Date.now() }] }
    QtObject { id: box; property bool active; property string why; property bool full: false; signal handedOver(); signal notHandedOver(); property var files: [{ id: "1", name: "notes.txt", kind: "text", preview: false, picture: "", icon: "", ending: ".txt" }] }
    QtObject { id: folders; property bool active; property string why; signal handedOver(); property var days: { var o = []; for (var i = 13; i >= 0; i--) o.push(new Date(2026, 11, 30 - i)); return o }
        property var rows: [{ id: "/x", name: "portfolio", state: "ok", branch: "main", files: 2, more: false, push: 0, pull: 0, days: [0, 2, 5, 1, 0, 0, 3, 4, 2, 0, 0, 6, 3, 2], fresh: [0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0] }] }
    QtObject { id: parts; property double memoryTotal: 8e9; property double memoryUsed: 3e9; property var apps: [{ name: "Firefox", icon: "", bytes: 1e9 }]; property var charge: [{ t: Date.now() - 6e6, level: 60, charging: false }, { t: Date.now() - 6e5, level: 50, charging: false }]
        property real cpu: 0.1; property real netRate: 1e6; property var cpuLine: [0.1, 0.4, 0.2]; property var netLine: [1e5, 1e6, 3e5]; function look(on) {} function watch(on) {} }
    Stand { id: stand; look: lk; media: player; countdown: clockwork; clips: copied; shelf: box; projects: folders; computer: parts; reduced: true; room: 1920 }
    Component { id: frameC; Frame { shell: stand; width: 948; height: 372 } }
    property var frame

    function init() { failOnWarning(/TypeError|ReferenceError|Binding loop|Unable to assign/); player.available = false; player.sought = -1; stand.dpr = 1; stand.room = 1920; stand.openPage = 0; stand.keyboardUsed = false
        stand.host = { homeClipboard: false, notes: 0, menuDir: Qt.resolvedUrl("menu"), open: function () {}, keepBar: function () {}, showNotes: function () {} } }
    function cleanup() { if (frame) frame.destroy(); frame = null; wait(1) }
    function show(page, dpr) { stand.dpr = dpr || 1; stand.openPage = page; stand.page.land(); stand.open(); frame = createTemporaryObject(frameC, tc); wait(40) }
    function find(item, test, out) { out = out || []; for (var i = 0; i < item.children.length; i++) { var c = item.children[i]; if (test(c)) out.push(c); find(c, test, out) } return out }
    function shows(c) { for (; c && c !== frame; c = c.parent) if (!c.visible || c.opacity < 0.01) return false; return true }
    // a place of the drawing (920 x 352), in the window
    readonly property real unit: 11 / 12
    readonly property real wall: 474 - 421.5
    function at(x, y) { return Qt.point(wall + x * unit, y * unit) }
    function click(x, y) { mouseClick(frame, at(x, y).x, at(x, y).y) }

    // width of the screen in logical px, and the panel on it
    function test_by_screen_data() {
        return [["1366x768", 1366, 843, 323], ["1920x1080", 1920, 843, 323], ["1920x1200", 1920, 843, 323], ["1920x1200 at 150 %", 1280, 843, 323], ["2880x1800 at 150 %", 1920, 843, 323],
                ["2560x1600 at 125 %", 2048, 843, 323], ["3840x2160 at 200 %", 1920, 843, 323], ["2560x1440", 2560, 920, 352], ["3840x2160", 3840, 920, 352],
                ["the last smaller one", 2090, 843, 323], ["the first full one", 2091, 920, 352], ["not known yet", 0, 920, 352]].map(function (r) { return { tag: r[0], room: r[1], w: r[2], h: r[3] } })
    }
    function test_by_screen(d) {
        var g = lk.geoFor(d.room)
        compare(2 * g.openHalfW, d.w); compare(g.openDepth, d.h); compare(g.unit, d.w === 920 ? 1 : 11 / 12)
        compare(2 * g.page.openHalfW, 920, "a page is laid out as drawn"); compare(g.page.openDepth, 352)
        ;["tabHalfW", "startHalfW", "tideDepth", "tideHill", "tideCorner"].forEach(function (k) { compare(g[k], lk.geo[k], "the tab is the same") })
        // what is drawn, not only what is planned
        var points = lk.outline("shape", 1, g.openDepth, 1, 1, 1500, g, 0).points
        var side = points.filter(function (p) { return p.y > 15 && p.y < d.h }).map(function (p) { return p.x }), low = Math.max.apply(null, points.map(function (p) { return p.y }))
        fuzzyCompare(Math.max.apply(null, side) - Math.min.apply(null, side), d.w, 1); verify(low >= d.h && low <= d.h + 15.01, low + "")
    }
    // a screen narrower than the panel: it keeps 12 px at each side, and the page is told the width it has
    function test_narrow_screens() {
        [640, 720, 800, 868].forEach(function (room) {
            var g = lk.geoFor(room)
            verify(2 * (g.openHalfW + g.openShoulder) <= room - 22, room + ""); fuzzyCompare(g.page.openHalfW * g.unit, g.openHalfW, 1e-9)
        })
    }

    function test_sharp_data() { var o = []; [1, 1.25, 1.5, 1.75, 2].forEach(function (k) { lk.pages.forEach(function (p, i) { o.push({ tag: p.id + " at " + k, page: i, k: k }) }) }); return o }
    function test_sharp(d) {
        show(d.page, d.k)
        var whole = function (v) { return Math.abs(v * d.k - Math.round(v * d.k)) < 1e-4 }
        var plain = find(frame, function (c) { return c.border !== undefined && c.width > 0 && c.height > 0 && shows(c) })
        verify(plain.length > 1)
        plain.forEach(function (c) {
            var a = c.mapToItem(frame, 0, 0), b = c.mapToItem(frame, c.width, c.height), what = c + " " + a + " " + b
            verify(whole(a.x) && whole(a.y) && whole(b.x) && whole(b.y), what)
            fuzzyCompare((b.x - a.x) * d.k, c.width, 1e-4, what + ": drawn in device pixels")
            verify(c.radius > 0, what + ": Qt would leave out a pixel too much under it"); verify(!(c.parent.rim > 0) || !c.border.pixelAligned, what)
        })
        // an icon: a picture of whole device pixels, drawn as many px large as it has, and the path in it as large as the icon
        var icons = find(frame, function (c) { return c.box !== undefined && c.width > 0 && shows(c) })
        verify(icons.length > 5)
        icons.forEach(function (c) {
            var a = c.mapToItem(frame, 0, 0), b = c.mapToItem(frame, c.width, c.height), p = c.mapToItem(frame, c.box.width, c.box.height), all = c.parent.mapToItem(frame, c.parent.width, c.parent.height), what = c.path.slice(0, 20) + " " + a + " " + b + " " + p
            if (c.parent.scale === 1) verify(whole(a.x) && whole(a.y) && whole(b.x) && whole(b.y) && whole(p.x) && whole(p.y), what)
            if (c.parent.scale === 1) fuzzyCompare(b.x - a.x, c.width, 1e-6, what)
            verify(Math.abs(p.x - all.x) * d.k <= 0.51 && Math.abs(p.y - all.y) * d.k <= 0.51 && c.box.width <= c.width && c.box.height <= c.height, what + " " + all)
        })
        find(frame, function (c) { return c.textFormat !== undefined && c.text !== "" && shows(c) }).forEach(function (c) {
            var a = c.mapToItem(frame, 0, 0), high = c.mapToItem(frame, 0, c.font.pixelSize).y - a.y
            verify(whole(a.y) || c.verticalAlignment === Text.AlignVCenter, "\"" + c.text + "\" " + a)
            verify(high > 10.99, "\"" + c.text + "\" is " + high + " px")
            verify(a.x > wall - 0.01 && c.mapToItem(frame, Math.min(c.width, c.contentWidth), 0).x < wall + 843.01 && c.mapToItem(frame, 0, c.height).y < 323 + 16, "\"" + c.text + "\" is inside")
        })
    }

    function test_icons_of_the_strip_are_where_they_are_seen() {
        show(0)
        for (var i = lk.pages.length - 1; i >= 0; i--) { click(44 + 48 * i, 313); compare(stand.openPage, i) }
    }
    function test_the_place_in_the_song() {
        player.available = true; player.playing = false; player.canSeek = true; show(0)
        var line = find(frame, function (c) { return c.timesY !== undefined })[0], a = line.mapToItem(frame, 0, 0), b = line.mapToItem(frame, line.width, 12)
        fuzzyCompare(b.x - a.x, line.width * unit, 1e-6)
        mousePress(frame, a.x + (b.x - a.x) / 4, b.y); mouseMove(frame, a.x + (b.x - a.x) * 0.75, b.y); wait(20)
        // the knob and the plate with the time stand under the pointer
        var round = find(line, function (c) { return c.border !== undefined && c.width === c.height && c.width === 11 && shows(c) })
        compare(round.length, 1); fuzzyCompare(round[0].mapToItem(frame, 5.5, 0).x, a.x + (b.x - a.x) * 0.75, 1)
        var plate = find(line, function (c) { return c.at !== undefined && shows(c) })[0]
        fuzzyCompare(plate.mapToItem(frame, plate.width / 2, 0).x, a.x + (b.x - a.x) * 0.75, 1.01)
        mouseRelease(frame, a.x + (b.x - a.x) * 0.75, b.y)
        fuzzyCompare(player.sought / player.length, 0.75, 0.005)
    }
    function test_a_ring_goes_round_its_button() {
        show(2); stand.keyboardUsed = true; stand.focusFirst(); wait(20)
        var ring = find(frame, function (c) { return c.border !== undefined && c.border.width === 2 && shows(c) })
        compare(ring.length, 1)
        var on = ring[0].parent.parent, a = ring[0].mapToItem(frame, 0, 0), b = ring[0].mapToItem(frame, ring[0].width, ring[0].height), p = on.mapToItem(frame, 0, 0), q = on.mapToItem(frame, on.width, on.height)
        verify(on.activeFocus)
        ;[[p.x, a.x], [p.y, a.y], [b.x, q.x], [b.y, q.y]].forEach(function (v) { verify(v[0] - v[1] > -1 && v[0] - v[1] < 5, v + "") })
    }
    // from one screen to the other while it is open
    function test_another_screen_while_open() {
        show(5); stand.room = 2560; wait(20)
        compare(stand.geo.openDepth, 352)
        var strip = find(frame, function (c) { return c.focusTabs !== undefined })[0]
        compare(strip.parent.scale, 1); mouseClick(frame, 474 - 460 + 44, 313); compare(stand.openPage, 0)
        stand.room = 1920; wait(20); compare(strip.parent.scale, unit); click(44 + 48, 313); compare(stand.openPage, 1)
    }
}
