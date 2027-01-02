// The places of the desktop's widgets on different screens (desktop/plasma-desktop-edit/KeepPlaces.qml), on a desk
// that does what Plasma's does when the size changes: it moves what is off the screen, from the top left, in 8 px steps.
import QtQuick
import QtTest
import "../../desktop/plasma-desktop-edit"
import "../../desktop/plasma-desktop-edit/EditGrid.js" as Grid
import "../../desktop/plasma-desktop-edit/Places.js" as Places

Item {
    id: screen
    width: 2600; height: 1500

    Component { id: card; Item { property int number; property bool editMode: false } }
    Item {
        id: desk
        property bool carrying: false
        property bool relayoutLock: false
        function all() { return Array.from(children) }
        onWidthChanged: plasma.restart()
        onHeightChanged: plasma.restart()
        Timer {
            id: plasma
            interval: 100
            onTriggered: desk.all().forEach(function (c) {
                c.x = 8 * Math.round(Math.max(0, Math.min(c.x, desk.width - c.width)) / 8)
                c.y = 8 * Math.round(Math.max(0, Math.min(c.y, desk.height - c.height)) / 8)
            })
        }
    }
    Component {
        id: making
        KeepPlaces {
            layout: desk
            dockTop: 99
            onKeep: (text) => { tc.writes++; saved = text }
            cards: function () { return desk.all().map(function (c) { return { id: c.number, item: c, width: 0, height: 0 } }) }
            put: function (list) {
                desk.carrying = true
                list.forEach(function (m) { m.item.x = m.rect.x; m.item.y = m.rect.y; m.item.width = m.rect.width; m.item.height = m.rect.height })
                desk.carrying = false
            }
        }
    }

    TestCase {
        id: tc
        name: "EditPlaces"
        when: windowShown
        property var keeper
        property int writes: 0

        function init() { writes = 0 }
        function cleanup() {
            keeper.destroy()
            desk.all().forEach(function (c) { c.parent = null; c.destroy() })
            wait(0)
        }
        function put(number, x, y, w, h) { return card.createObject(desk, { number: number, x: x, y: y, width: w || 160, height: h || 160 }) }
        function show(w, h) {
            desk.width = w; desk.height = h - 48
            if (keeper) {
                keeper.size = w + "x" + h
                wait(0)
                tryVerify(function () { return !keeper.settling }, 2000)
            }
        }
        function start(w, h, saved) {
            keeper = null
            show(w, h)
            plasma.stop()   // the screen was this size already
            keeper = making.createObject(screen, { size: w + "x" + h, saved: saved || "" })
            tryVerify(function () { return !keeper.settling }, 2000)
        }
        function at(c) { return [c.x, c.y, c.width, c.height].join(",") }
        function where() { return desk.all().map(function (c) { return c.number + ":" + at(c) }).sort().join(" ") }
        function whole(name) {
            var seen = desk.all().filter(function (c) { return c.visible })
            seen.forEach(function (c, i) {
                verify(c.x >= 0 && c.y >= 0 && c.x + c.width <= desk.width && c.y + c.height <= desk.height, name + ": " + c.number + " is on the screen, " + at(c))
                seen.slice(i + 1).forEach(function (o) { verify(!Grid.overlaps(box(c), box(o)), name + ": " + c.number + " and " + o.number + " stand apart") })
            })
        }
        function box(c) { return { x: c.x, y: c.y, width: c.width, height: c.height } }

        function test_an_older_layout_stays_as_it_is() {
            // As Plasma saved it before this: the clock of a new account, a group on the old grid, one put by hand.
            put(3, 24, 24); put(4, 24, 200, 336); put(5, 24, 376, 336); put(9, 1000, 610)
            var was = where()
            start(1440, 900)
            compare(where(), was); compare(writes, 1, "taken over once")
            show(1920, 1080); show(1440, 900)
            compare(where(), was); compare(writes, 1, "a screen writes nothing")
        }
        function test_a_group_keeps_its_corner() {
            var tl = put(1, 16, 16), tr = put(2, 1264, 16), tr2 = put(3, 1088, 192, 336), br = put(4, 1264, 577), bl = put(5, 16, 577)
            start(1440, 900)
            ;[[1920, 1080], [1366, 768], [2560, 1440], [1600, 900]].forEach(function (s) {
                show(s[0], s[1])
                var low = s[1] - 48 - 99 - 16 - 160
                compare([tl.x, tl.y], [16, 16]); compare([tr.x, tr.y], [s[0] - 176, 16]); compare([tr2.x, tr2.y], [s[0] - 352, 192])
                compare([br.x, br.y], [s[0] - 176, low]); compare([bl.x, bl.y], [16, low])
                whole(s.join("x"))
            })
        }
        function test_a_long_group_stays_together() {
            // Four in a column: the lowest is nearer to the bottom, but the column begins at the top.
            var c = [16, 192, 368, 544].map(function (y, i) { return put(i + 1, 16, y) })
            start(1440, 900)
            show(1920, 1200)
            compare(c.map(function (i) { return i.y }), [16, 192, 368, 544])
        }
        function test_each_screen_gives_back_what_was_made_there() {
            var a = put(1, 16, 16), b = put(2, 1264, 16)
            start(1440, 900)
            var home = where()
            show(1920, 1080)
            compare(at(b), "1744,16,160,160")
            // On the large screen the person puts it somewhere else.
            b.x = 800; b.y = 400
            tryCompare(tc, "writes", 2, 2000)
            show(1440, 900); compare(where(), home)
            show(1920, 1080); compare(at(b), "800,400,160,160")
            show(1366, 768); whole("1366x768")
            show(1440, 900); compare(where(), home); compare(writes, 2)
            // The same after signing out and in.
            var text = keeper.saved
            keeper.destroy(); a.x = 300; b.x = 700; b.y = 8
            start(1440, 900, text)
            compare(where(), home)
        }
        function test_nothing_off_the_screen_and_nothing_stacked() {
            // The ten widgets, small and medium, in two corners.
            var small = [1, 2, 3, 4], n = 5
            small.forEach(function (i) { put(i, 16 + 176 * ((i - 1) % 2), 16 + 176 * Math.floor((i - 1) / 2)) })
            for (var y = 0; y < 3; y++) for (var x = 0; x < 2; x++) put(n++, 1920 - 352 - 352 * x, 16 + 176 * y, 336)
            start(1920, 1080)
            whole("1920x1080")
            var home = where()
            ;[[1366, 768], [1280, 720], [1440, 900], [1024, 768], [3840, 2160]].forEach(function (s) {
                show(s[0], s[1]); whole(s.join("x"))
                verify(s[0] < 1366 || keeper.away.length === 0, "all ten have room on " + s.join("x"))
            })
            show(1920, 1080); compare(where(), home); compare(writes, 1)
        }
        // Ten widgets from the top left; on a lower screen the last row has no room. Those that move stand in the rows
        // that are there, not a few pixels beside them.
        function test_moved_widgets_stand_in_the_rows() {
            var home = [[16, 16], [16, 192], [16, 368, 336], [16, 544], [16, 720], [192, 16, 336], [192, 192, 336], [192, 544], [192, 720, 336], [368, 368]]
            home.forEach(function (r, i) { put(i + 1, r[0], r[1], r[2] || 160) })
            start(1920, 1080)
            var before = where()
            ;[[1536, 864], [1440, 900], [1366, 768], [1280, 800]].forEach(function (s) {
                show(s[0], s[1])
                desk.all().forEach(function (a) {
                    desk.all().forEach(function (b) {
                        var dx = Math.abs(a.x - b.x), dy = Math.abs(a.y - b.y)
                        verify(dy === 0 || dy >= 16, s + ": rows " + a.y + " and " + b.y)
                        verify(dx === 0 || dx >= 16, s + ": columns " + a.x + " and " + b.x)
                    })
                })
            })
            show(1920, 1080)
            compare(where(), before)
        }
        function test_no_room_is_not_lost() {
            for (var i = 0; i < 12; i++) put(i + 1, 16 + 352 * (i % 4), 16 + 176 * Math.floor(i / 4), 336)
            start(1920, 1080)
            var home = where()
            show(800, 600); whole("800x600")
            verify(keeper.away.length > 0)
            compare(desk.all().filter(function (c) { return !c.visible }).length, keeper.away.length)
            // A change there keeps the ones that wait.
            desk.all().filter(function (c) { return c.visible })[0].x += 40
            tryCompare(tc, "writes", 2, 2000)
            show(1920, 1080)
            compare(where(), home); compare(keeper.away.length, 0)
            verify(desk.all().every(function (c) { return c.visible }))
        }
        // ---- files on the desktop ----
        function test_a_moved_widget_covers_no_file() {
            // On the smaller screen the second one has no room below the first, and goes where no file is.
            put(1, 16, 16); put(2, 16, 730)
            start(1920, 1080)
            var there = [{ x: 200, y: 20, width: 98, height: 108 }]
            keeper.files = function () { return there }
            show(700, 460)
            verify(!Grid.overlaps(box(desk.all()[1]), there[0]), where())
            // Files everywhere: the widget is still shown.
            there = [{ x: 0, y: 0, width: 3000, height: 3000 }]
            show(702, 460)
            compare(keeper.away.length, 0)
        }
        function test_a_widget_from_plasmas_own_list_goes_beside_the_files() {
            var there = [6, 126, 246].map(function (y) { return { x: 1336, y: y, width: 98, height: 108 } })
            var old = put(1, 1264, 200)   // from before this: it stays
            start(1440, 900)
            keeper.files = function () { return there }
            var late = put(2, 1200, 8, 200, 100)
            tryCompare(tc, "writes", 2, 2000)
            verify(!there.some(function (f) { return Grid.overlaps(box(late), f) }), at(late)); whole("added")
            compare(at(old), "1264,200,160,160"); compare([late.width, late.height], [200, 100])
            // Moved onto them in Plasma's edit mode.
            late.x = 1230; late.y = 20
            tryCompare(tc, "writes", 3, 2000)
            verify(!there.some(function (f) { return Grid.overlaps(box(late), f) }), at(late)); whole("moved")
            // One that covers no file stays exactly where it was put.
            late.x = 611; late.y = 433
            tryCompare(tc, "writes", 4, 2000); compare(at(late), "611,433,200,100")
        }
        function test_it_waits_for_the_files() {
            var c = put(1, 16, 757)
            start(1920, 1080)
            keeper.filesReady = false
            desk.width = 1440; desk.height = 852; keeper.size = "1440x900"
            wait(800); verify(keeper.settling)
            keeper.filesReady = true
            tryCompare(keeper, "settling", false, 1000); compare(c.y, 577)
            // Not for ever.
            keeper.filesReady = false
            desk.width = 1366; desk.height = 720; keeper.size = "1366x768"
            tryCompare(keeper, "settling", false, 5000)
        }
        function test_the_places_are_kept_again_after_the_dot_style() {
            // The desktop starts while the Dot style's tiles are there, and they leave later.
            var c = put(1, 16, 16), tile = put(2, 480, 80)
            keeper = null; show(1440, 900); plasma.stop()
            var dot = true
            var saved = JSON.stringify({ sizes: { "1440x900": { at: 1, cards: { "1": [0, 16, 16, 160, 160] } } } })
            keeper = making.createObject(screen, { size: "1440x900", saved: saved, ours: function () { return !dot } })
            wait(500)
            dot = false; tile.parent = null; tile.destroy()
            wait(800); writes = 0
            c.x = 192
            tryCompare(tc, "writes", 1, 2000)
            compare(Places.parse(keeper.saved).sizes["1440x900"].cards["1"], [0, 192, 16, 160, 160])
        }
        // Plasma starts with the Dot style's tiles on the desktop and the widgets where they stand by then; the tiles
        // leave later. sizes: what was written down before.
        function backFromDot(w, h, sizes) {
            var there = desk.all(), tile = put(99, 480, 560), dot = true, plain = JSON.stringify({ dock: 1, sizes: sizes })
            keeper = null; show(w, h); plasma.stop()
            keeper = making.createObject(screen, { size: w + "x" + h, saved: plain, ours: function () { return !dot } })
            wait(500)
            compare(Places.parse(keeper.saved), { sizes: Places.parse(plain).sizes, missed: true })
            dot = false; tile.parent = null; tile.destroy()
            tryVerify(function () { return !keeper.settling }, 2000)
            wait(800)
            verify(!Places.parse(keeper.saved).missed)
            return there.map(at)
        }
        function test_the_tiles_leave_before_this_has_looked() {
            // Going back starts Plasma anew and takes the tiles away at once.
            var c = put(1, 16, 16), dot = false
            keeper = null; show(1440, 900); plasma.stop()
            var saved = JSON.stringify({ sizes: { "1440x900": { at: 1, cards: { "1": [0, 16, 16, 160, 160] } } } })
            keeper = making.createObject(screen, { size: "1440x900", saved: saved, ours: function () { return !dot } })
            tryVerify(function () { return !keeper.settling }, 2000)
            dot = true
            var tile = put(99, 480, 560)
            wait(800)
            saved = keeper.saved; keeper.destroy()
            c.x = 960; c.y = 400; tile.parent = null; tile.destroy()
            keeper = making.createObject(screen, { size: "1440x900", saved: saved })
            tryVerify(function () { return !keeper.settling }, 2000)
            compare(at(c), "960,400,160,160")
            // The next start leaves it there too.
            keeper.destroy(); c.x = 968
            keeper = making.createObject(screen, { size: "1440x900", saved: keeper.saved })
            tryVerify(function () { return !keeper.settling }, 2000)
            compare(at(c), "960,400,160,160")
        }
        function test_a_widget_moved_in_the_dot_style_stays_there() {
            var old = { "1920x1080": { at: 1, cards: { "1": [0, 32, 32, 160, 160] } },
                        "1440x900": { at: 2, cards: { "1": [0, 16, 16, 160, 160], "2": [0, 192, 16, 160, 160] } } }
            put(1, 960, 400); put(2, 192, 16)
            compare(backFromDot(1440, 900, old), ["960,400,160,160", "192,16,160,160"])
            // Written down for this screen only.
            var kept = Places.parse(keeper.saved).sizes
            compare(kept["1440x900"].cards["2"], [0, 192, 16, 160, 160])
            compare(kept["1440x900"].cards["1"].slice(1, 3), [1440 - 960 - 160, 852 - 99 - 400 - 160])
            compare(kept["1920x1080"].cards, { "1": [0, 32, 32, 160, 160] })
        }
        function test_the_top_bar_comes_later_than_the_widgets() {
            // Plasma starts with a desktop as high as the screen; the bar takes its part half a second later.
            var c = put(1, 1224, 568)
            keeper = null; desk.width = 1440; desk.height = 900; plasma.stop()
            keeper = making.createObject(screen, { size: "1440x900", saved: JSON.stringify({ dock: 1, missed: true, sizes: {
                "1440x900": { at: 1, cards: { "1": [3, 256, 189, 160, 160] } } } }) })
            wait(800)
            desk.height = 864
            tryVerify(function () { return !keeper.settling }, 2000)
            compare(at(c), "1224,568,160,160")
            compare(Places.parse(keeper.saved), { sizes: { "1440x900": { at: 2, cards: { "1": [3, 56, 37, 160, 160] } } } })
        }
        function test_two_that_changed_places_in_the_dot_style() {
            put(1, 192, 16); put(2, 16, 16)
            compare(backFromDot(1440, 900, { "1440x900": { at: 1, cards: { "1": [0, 16, 16, 160, 160], "2": [0, 192, 16, 160, 160] } } }),
                    ["192,16,160,160", "16,16,160,160"])
        }
        function test_moved_in_the_dot_style_on_a_screen_without_places() {
            // The places there were worked out from another screen, and none was written down.
            put(1, 640, 304); put(2, 16, 192)
            compare(backFromDot(1920, 1080, { "1440x900": { at: 1, cards: { "1": [0, 16, 16, 160, 160], "2": [0, 16, 192, 160, 160] } } }),
                    ["640,304,160,160", "16,192,160,160"])
            verify(Places.parse(keeper.saved).sizes["1920x1080"])
        }
        function test_nothing_moved_in_the_dot_style() {
            // Plasma rounds a place to its own cells when it starts.
            var old = { "1440x900": { at: 1, cards: { "1": [3, 16, 16, 160, 160], "2": [0, 16, 16, 160, 160] } } }
            put(1, 1264, 576); put(2, 16, 16)
            compare(backFromDot(1440, 900, old), ["1264,577,160,160", "16,16,160,160"])
            compare(Places.parse(keeper.saved).sizes, old)
        }
        function test_a_screen_first_seen_in_the_dot_style() {
            // Plasma took the places of the larger screen over, from the top left, and moved the last one in.
            var old = { "1920x1080": { at: 1, cards: { "1": [1, 16, 16, 160, 160], "2": [0, 16, 16, 160, 160], "3": [0, 16, 720, 160, 160] } } }
            put(1, 1120, 16); put(2, 16, 16); put(3, 16, 592)
            var now = backFromDot(1280, 800, old)
            compare(now.slice(0, 2), ["1104,16,160,160", "16,16,160,160"])
            verify(desk.all()[2].y + 160 <= 752 - 99, now[2])
            compare(Places.parse(keeper.saved).sizes, old)
        }
        function test_a_lower_area_moves_the_bottom_group() {
            var low = put(1, 16, 577), high = put(2, 16, 16)
            start(1440, 900)
            desk.height = 864   // the bar became lower
            tryCompare(low, "y", 589); compare(high.y, 16)
        }
        // The margins count from the lower edge of the top bar, whatever its height is, also when the places were kept
        // under a bar of another height (the bar went from 48 to 36 px).
        function test_the_margins_start_at_the_bar_data() {
            return [36, 44, 48, 60].map(function (bar) { return { tag: bar + " px", bar: bar } })
        }
        function test_the_margins_start_at_the_bar(d) {
            var low = put(1, 1744, 1032 - 99 - 16 - 160), high = put(2, 16, 16)
            start(1920, 1080)
            low.x -= 176   // written down under the 48 px bar
            tryCompare(tc, "writes", 2, 2000)
            var kept = keeper.saved
            keeper.destroy(); wait(0)
            desk.height = 1080 - d.bar   // the next sign-in
            keeper = making.createObject(screen, { size: "1920x1080", saved: kept })
            tryVerify(function () { return !keeper.settling }, 2000)
            compare(at(high), "16,16,160,160")
            compare(at(low), [1568, 1080 - d.bar - 99 - 16 - 160, 160, 160].join(","))
            compare(writes, 2, "a bar of another height is no change by a person")
        }
        // The dock was 79 or 99 px high when these were written down; now its size follows the screen.
        function test_nothing_moves_when_the_dock_gets_another_size_data() {
            return [[1366, 768, 79], [1280, 800, 79], [1440, 900, 99], [1920, 1080, 99], [1920, 1200, 99], [2560, 1440, 99]].map(function (s) {
                return { tag: s[0] + "x" + s[1], w: s[0], h: s[1], was: s[2] } })
        }
        function test_nothing_moves_when_the_dock_gets_another_size(d) {
            var low = d.h - 48 - d.was - 16 - 160
            put(1, 16, 16); put(2, 16, low); put(3, d.w - 176, low); put(4, d.w - 352, low - 176, 336); put(5, d.w - 176, 16)
            var home = where(), sizes = {}
            sizes[d.w + "x" + d.h] = { at: 1, cards: { "1": [0, 16, 16, 160, 160], "2": [2, 16, 16, 160, 160], "3": [3, 16, 16, 160, 160], "4": [3, 16, 192, 336, 160], "5": [1, 16, 16, 160, 160] } }
            keeper = null; show(d.w, d.h); plasma.stop()
            keeper = making.createObject(screen, { size: d.w + "x" + d.h, dockTop: Grid.dockTop(d.h), saved: JSON.stringify({ sizes: sizes }) })
            tryVerify(function () { return !keeper.settling }, 2000)
            compare(where(), home); compare(writes, 0)
            // A change is written down once, and the starts after it leave all in place too.
            desk.all()[0].x = 208
            tryCompare(tc, "writes", 1, 2000)
            home = where()
            var kept = keeper.saved
            for (var i = 0; i < 2; i++) {
                keeper.destroy(); wait(0)
                keeper = making.createObject(screen, { size: d.w + "x" + d.h, dockTop: Grid.dockTop(d.h), saved: kept })
                tryVerify(function () { return !keeper.settling }, 2000)
                compare(where(), home)
            }
            compare(writes, 1)
        }
        function test_a_widget_added_elsewhere_comes_along() {
            put(1, 16, 16)
            start(1440, 900)
            show(1920, 1080)
            put(7, 1744, 16)
            tryCompare(tc, "writes", 2, 2000)
            show(1440, 900)
            compare(where(), "1:16,16,160,160 7:1264,16,160,160")
            // Removed: it leaves every size.
            desk.all()[1].parent = null
            tryCompare(tc, "writes", 3, 2000)
            compare(Places.parse(keeper.saved).sizes["1920x1080"].cards[7], undefined)
        }
        function test_a_place_plasma_rounded_is_put_right() {
            var c = put(1, 1190, 16)
            start(1366, 768)
            c.x = 1192
            tryCompare(c, "x", 1190, 2000); compare(writes, 1)
        }
        function test_while_plasma_edits_nothing_is_written() {
            var c = put(1, 16, 16)
            start(1440, 900)
            c.editMode = true; c.x = 500
            wait(900); compare(writes, 1)
            c.x = 600; c.editMode = false
            tryCompare(tc, "writes", 2, 2000)
            compare(Places.parse(keeper.saved).sizes["1440x900"].cards[1].slice(0, 3), [0, 600, 16])
        }
        function test_nonsense_in_the_settings_data() {
            return ["{", "[]", "{\"sizes\":[]}", "{\"sizes\":{\"1440x900\":null}}", "{\"sizes\":{\"1440x900\":{\"at\":1,\"cards\":{\"1\":[0,\"a\",null,1,1],\"2\":\"x\"}}}}"].map(function (t) { return { tag: t, text: t } })
        }
        function test_nonsense_in_the_settings(d) {
            put(1, 16, 16); put(2, 192, 16)
            var was = where()
            start(1440, 900, d.text)
            compare(where(), was)
        }
        function test_a_bad_entry_is_skipped_and_the_others_are_kept_data() {
            var good = "\"1280x800\":{\"at\":2,\"cards\":{\"1\":[0,192,192,160,160]}}"
            return ["\"1440x900\":{\"at\":3},", "\"1440x900\":{\"at\":3,\"cards\":7},", "\"1440x900\":\"x\",", "\"1440x900\":{\"at\":3,\"cards\":{\"1\":[0,1e300,16,160,160]}},",
                    "\"1440x900\":{\"at\":3,\"cards\":{\"1\":[9,16,16,160,160]}},", "\"zz\":{\"at\":\"y\",\"cards\":{\"1\":[0,16,16,160,160]}},"]
                .map(function (t) { return { tag: t, text: "{\"sizes\":{" + t + good + "}}" } })
        }
        function test_a_bad_entry_is_skipped_and_the_others_are_kept(d) {
            var c = put(1, 16, 16), other = put(2, 544, 16)
            start(1440, 900, d.text)
            compare(at(c), "192,192,160,160")
            compare(at(other), "544,16,160,160")
            verify(c.visible && !keeper.settling)
            // And a change is still written down.
            c.x = 368
            tryVerify(function () { return keeper.saved !== d.text }, 2000)
            var kept = Places.parse(keeper.saved).sizes
            compare(kept["1440x900"].cards[1].slice(0, 3), [0, 368, 192])
            compare(kept["1280x800"].cards[1].slice(0, 3), [0, 192, 192])
            verify(kept["1440x900"].at > 2)
        }
    }
}
