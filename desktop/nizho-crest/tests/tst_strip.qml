import QtQuick
import QtTest
import "../qml"
import "../qml/Contour.js" as C
import "../qml/looks/nizho"
import "../qml/looks/nizho/pages.js" as Pages
import "../qml/looks/nizho/Icons.js" as Icons

// The strip under the pages: an icon only for a page that exists, places from the approved drawing (V9), the hill
// under the open page, pages that live only while they are open, keyboard, pointer, the gear, the light green.
TestCase {
    id: tc
    name: "Strip"
    visible: true
    when: windowShown
    width: 948; height: 372

    Look { id: lk }
    readonly property var three: ["a", "b", "c"].map(function (n) {
        return { id: n, name: "Page " + n, file: Qt.resolvedUrl("TestPage.qml"), on: Icons.house, off: Icons.houseLine } })

    Player { id: nothing; available: false; live: false; playing: false; title: ""; artist: ""; length: 0; hasPosition: false; canPrevious: false; canNext: false; canToggle: false }
    Stand { id: stand; look: lk; media: nothing; wantOpen: true; p: 1; page.plain: stand.reduced }
    Component { id: frameC; Frame { shell: stand; width: 948; height: 372 } }
    property var frame

    function init() {
        lk.pages = three
        stand.dpr = 1; stand.room = 2560; stand.reduced = false; stand.keyboardUsed = false; stand.calls = []; stand.wantOpen = true; stand.p = 1; stand.mapped = true
        stand.openPage = 0; stand.page.land(); stand.barButton = false; stand.barKept = false
        frame = createTemporaryObject(frameC, tc)
    }
    function find(item, test, out) {
        out = out || []
        for (var i = 0; i < item.children.length; i++) { var c = item.children[i]; if (test(c)) out.push(c); find(c, test, out) }
        return out
    }
    function strip() { return find(frame, function (c) { return c.focusTabs !== undefined })[0] }
    function tabs() { return find(strip(), function (c) { return c.down !== undefined }) }
    function pages() { return find(frame, function (c) { return c.ticks !== undefined }) }
    function icons(item) { return find(item, function (c) { return c.path !== undefined && c.size !== undefined && c.visible && c.opacity > 0.5 }) }
    function gear() { return find(strip(), function (c) { return c.label === "Crest in Settings" })[0] }
    function inPanel(item) { var q = item.mapToItem(frame, 0, 0); return Qt.point(q.x - (474 - stand.geo.openHalfW), q.y) }

    function test_only_pages_that_exist() {
        var order = ["home", "clipboard", "timer", "files", "projects", "system", "privacy"], last = -1
        verify(Pages.pages.length >= 1)
        Pages.pages.forEach(function (e) {
            verify(order.indexOf(e.id) > last, e.id + " stands in the order of the drawing"); last = order.indexOf(e.id)
            verify(e.name !== "" && e.on !== "" && e.off !== "" && e.on !== e.off)
            var c = Qt.createComponent("../qml/looks/nizho/" + e.file)
            compare(c.status, Component.Ready, e.file + ": " + c.errorString())
        })
        lk.pages = Pages.pages
        compare(tabs().length, Pages.pages.length)
    }

    // V9: icons 22 px, 33 + 48 n from the left wall, 302 down, the open one 13 lower; the gear at 865
    function test_places_of_the_drawing_data() { return [1, 1.25, 1.5, 1.75, 2].map(function (d) { return { tag: "" + d, dpr: d } }) }
    function whole(item) {
        var q = item.mapToItem(frame, 0, 0)
        return [q.x, q.y].every(function (v) { return Math.abs(v * stand.dpr - Math.round(v * stand.dpr)) < 1e-6 })
    }
    function test_places_of_the_drawing(data) {
        stand.dpr = data.dpr
        stand.openPage = 1; stand.page.land(); wait(0)
        tabs().forEach(function (t, i) {
            var one = icons(t); compare(one.length, 1); compare(one[0].size, 22)
            var at = inPanel(one[0])
            // the nearest device pixel, and a whole one
            verify(Math.abs(at.x - (33 + 48 * i)) <= 1 / data.dpr + 1e-6, i + ": " + at.x)
            verify(whole(one[0]))
            verify(Math.abs(at.y - (i === 1 ? 315 : 302)) <= 1 / data.dpr + 1e-6, i + ": " + at.y)
            compare(one[0].path, i === 1 ? three[i].on : three[i].off)
        })
        var g = inPanel(icons(gear())[0])
        verify(Math.abs(g.x - 865) <= 1 / data.dpr + 1e-6 && Math.abs(g.y - 302) <= 1 / data.dpr + 1e-6 && whole(icons(gear())[0]), "gear " + g.x + ", " + g.y)
    }

    // A screen reader does the first action a tab offers: that is the press only while the tab takes no focus of its own.
    function test_a_screen_reader_opens_a_page() {
        tabs().forEach(function (t, i) {
            compare(t.Accessible.role, Accessible.PageTab)
            compare(t.Accessible.focusable, false, "tab " + i + " offers a focus action before the press")
            t.Accessible.pressAction()
            compare(stand.openPage, i)
            compare(t.Accessible.selected, true)
        })
    }

    function test_the_hill_stands_under_the_open_page() {
        for (var n = 0; n < 3; n++) {
            stand.openPage = n; stand.page.land()
            var line = frame.hillLine(stand.edgePts, 14)
            var lowest = stand.outline.points.reduce(function (a, b) { return b.y > a.y ? b : a })
            verify(Math.abs(lowest.x - 14 - (44 + 48 * n)) <= 4, "the hill is at " + lowest.x)
            // V9: 60 px to both sides, not up the corner; whole device pixels thick, inside the edge
            var xs = line.map(function (q) { return q.x - 14 })
            compare(Math.max.apply(null, xs), 104 + 48 * n)
            verify(Math.abs(Math.min.apply(null, xs) - Math.max(26, 48 * n - 16)) <= 0.25)
            verify(line.length > 8 && line.every(function (q, i) { return i === 0 || q.x < line[i - 1].x }), "from right to left, no jump back")
            verify(line.every(function (q) { return q.y < 352 + 15 && q.y > 350 }))
            compare(frame.hillThick, 2)
            // both ends run out, over 24 px, on Home on the left as far as the icon; under the icon the full colour
            var f = frame.hillFade(line, 14), w = f.y - f.x, at = 14 + 44 + 48 * n
            fuzzyCompare((1 - f.w) * w, 24, 1e-3); fuzzyCompare(f.z * w, n ? 24 : 18, 0.25)
            verify(f.x + f.z * w <= at + 0.001 && f.x + f.w * w >= at)
            var band = frame.band(line, frame.hillThick)
            compare(band.length, 2 * line.length)
            for (var k = 0; k < line.length; k++)
                fuzzyCompare(Math.hypot(band[k].x - band[band.length - 1 - k].x, band[k].y - band[band.length - 1 - k].y), 2, 1e-6)
        }
    }

    function test_a_page_lives_while_it_is_open() {
        compare(pages().length, 1)
        var a = pages()[0]
        tryVerify(function () { return a.ticks > 2 })
        stand.openPage = 2
        compare(pages().length, 2, "the old one goes while the new one comes")
        tryVerify(function () { return pages().length === 1 })
        stand.p = 0.5; stand.wantOpen = false
        var t = pages()[0].ticks
        wait(50); compare(pages()[0].ticks, t, "no clock runs once the panel closes")
        stand.p = 0
        tryVerify(function () { return pages().length === 0 })
        verify(!strip(), "and no strip")
    }

    function test_reduced_motion() {
        stand.reduced = true
        stand.openPage = 2
        compare(stand.page.place, 2, "the hill is there at once")
        find(frame, function (c) { return c.wanted !== undefined }).forEach(function (l) { compare(l.x, l.open ? 0 : l.x < 0 ? -36 : 36) })
        tryVerify(function () { return pages().length === 1 })
    }

    // A ring only after a key; the keyboard is on the page's own control all the same.
    function test_keyboard() {
        stand.focusFirst()
        compare(find(frame, function (c) { return c.activeFocus && c.objectName === "spot" }).length, 1)
        strip().focusTabs()
        var ring = function () { return find(strip(), function (c) { return c.border !== undefined && c.border.width > 0 && c.visible }) }
        compare(ring().length, 0, "no ring before a key")
        keyClick(Qt.Key_Right)
        compare(stand.openPage, 1); compare(ring().length, 1)
        keyClick(Qt.Key_Right); keyClick(Qt.Key_Right)
        compare(stand.openPage, 2, "the row ends there")
        keyClick(Qt.Key_Left); compare(stand.openPage, 1)
        stand.keyboardUsed = false; compare(ring().length, 0)
        compare(tabs().map(function (t) { return t.Accessible.name + (t.Accessible.selected ? "*" : "") }).join(), "Page a,Page b*,Page c")
    }

    // What a page puts into the strip never reaches the icons or the gear, however many pages there are.
    function test_the_strip_has_room() {
        var seven = [0, 1, 2, 3, 4, 5, 6].map(function (n) { return { id: n ? "" + n : "home", name: "Page " + n, file: Qt.resolvedUrl(n ? "TestPage.qml" : "../qml/looks/nizho/MediaPage.qml"), on: Icons.house, off: Icons.houseLine } })
        lk.pages = seven
        nothing.available = true
        nothing.players = ["A player with a long name", "Another player with a long name", "Third"].map(function (n, i) { return { name: n, service: n, current: !i } });
        [[2560, false], [2560, true], [640, false], [640, true]].forEach(function (k) {
            var room = k[0]
            stand.room = room; stand.barButton = k[1]
            var end = tabs().map(function (t) { return inPanel(t).x + t.width }).reduce(function (a, b) { return Math.max(a, b) })
            var row = find(frame, function (c) { return c.most !== undefined })[0]
            verify(inPanel(row).x >= end, room + ": " + inPanel(row).x + " " + end)
            var next = k[1] ? find(strip(), function (c) { return c.asked !== undefined })[0] : gear()
            verify(inPanel(row).x + row.width <= inPanel(next).x)
            verify(inPanel(next).x + next.width <= stand.geo.openHalfW * 2)
        })
        nothing.available = false; nothing.players = []
    }

    function test_show_top_bar() {
        var b = function () { return find(strip(), function (c) { return c.asked !== undefined })[0] }
        verify(!b().visible, "only where the bar hides")
        stand.barButton = true
        compare(b().text, "Show top bar"); 
        // as drawn (31-crest-home): 116 x 32, 75 px from the right wall, in the grey of the bars, its words a little bolder
        compare([inPanel(b()).x, inPanel(b()).y, b().width, b().height].join(), "729,296,116,32")
        compare(String(b().fill), String(lk.track)); compare(b().weight, Font.Medium)
        mouseClick(b()); compare(b().text, "Hide top bar")
        mouseClick(b()); compare(b().text, "Show top bar")
        compare(stand.calls.join(), "keepBar true,keepBar false")
        // Crest opens again while the bar it brought back shows: the way back is there.
        stand.barKept = true
        compare(b().text, "Hide top bar")
        mouseClick(b()); compare(stand.calls.pop(), "keepBar false"); verify(!stand.barKept)
        stand.room = 640
        compare(b().text, ""); verify(b().path !== ""); compare(b().Accessible.name, "Show top bar")
    }

    function test_pointer() {
        mouseMove(tabs()[2], 20, 20)
        tryVerify(function () { return find(tabs()[2], function (c) { return c.text === "Page c" && c.visible }).length === 1 })
        mouseClick(tabs()[2], 20, 20)
        compare(stand.openPage, 2)
        compare(gear().Accessible.name, "Crest in Settings")
        mouseClick(gear())
        compare(stand.calls.join(), "open settings,close")
    }

    function contrast(a, b) {
        var l = function (c) { return [c.r, c.g, c.b].map(function (v) { return v <= 0.03928 ? v / 12.92 : Math.pow((v + 0.055) / 1.055, 2.4) }).reduce(function (s, v, i) { return s + v * [0.2126, 0.7152, 0.0722][i] }, 0) }
        var x = l(a), y = l(b); return (Math.max(x, y) + 0.05) / (Math.min(x, y) + 0.05)
    }
    function test_accent() {
        var light = Qt.color("#f6f7f9"), dark = Qt.color("#17191d"), green = Qt.color("#4db491")
        verify(Qt.colorEqual(lk.accentOn(green, light), "#0e8a5f")); verify(Qt.colorEqual(lk.accentOn(green, dark), "#3ad19a"))
        var own = ["#ffd400", "#4d9fe0", "#ff8a80", "#777777", "#123456", "#ffffff"]
        own.forEach(function (c) {
            verify(contrast(Qt.color(lk.accentOn(Qt.color(c), light)), light) >= 3, c)
            verify(Qt.colorEqual(lk.accentOn(Qt.color(c), dark), c), "dark: as the user chose it")
        })
        verify(Qt.colorEqual(lk.accentOn(Qt.color("#123456"), light), "#123456"), "dark enough: left alone")
    }

    // Nizho's two schemes get Crest's own warm face, any other scheme keeps its colours. Text 4.5:1, lines 3:1.
    Component { id: lookC; Look { } }
    function test_the_face_data() {
        return [{ tag: "Nizho light", w: "#f6f7f9", t: "#111111", face: "#faf9f6", ink: "#1a1d1c", accent: "#0e8a5f" },
                { tag: "Nizho dark", w: "#17191d", t: "#f1f1f1", face: "#171a19", ink: "#f1f0ec", accent: "#3ad19a" },
                { tag: "another", w: "#eff0f1", t: "#232629", face: "#eff0f1", ink: "#232629", accent: "#0e8a5f" },
                { tag: "high contrast", w: "#000000", t: "#ffffff", face: "#000000", ink: "#ffffff", accent: "#3ad19a" }]
    }
    function test_the_face(d) {
        var l = createTemporaryObject(lookC, tc, { window: d.w, windowInk: d.t, highlight: "#4db491" })
        verify(Qt.colorEqual(l.face, d.face), "face " + l.face); verify(Qt.colorEqual(l.ink, d.ink), "ink " + l.ink)
        verify(Qt.colorEqual(l.accent, d.accent), "accent " + l.accent)
        verify(contrast(l.ink, l.face) >= 7); verify(contrast(l.ink2, l.face) >= 4.5, "second text " + contrast(l.ink2, l.face))
        verify(contrast(l.warn, l.face) >= (l.warm ? 4.5 : 3), "warning " + contrast(l.warn, l.face)); verify(contrast(l.accent, l.face) >= 3)
    }
}
