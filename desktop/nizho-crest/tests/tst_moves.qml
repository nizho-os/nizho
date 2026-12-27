import QtQuick
import QtTest
import "../qml"
import "../qml/Motion.js" as M
import "../qml/looks/nizho"

// How Crest moves: the springs, turning round half way, one song after another, reduced motion, and what is
// drawn at every point of an opening. (Contour.js: tst_contour.qml.)
TestCase {
    id: tc
    name: "Moves"
    visible: true
    when: windowShown
    width: 948; height: 372

    Look { id: lk }
    Player { id: fake }
    Stand { id: stand; look: lk; media: fake }
    QtObject {
        id: timer
        property bool running: false
        property bool paused: false
        property bool failed: false
        property int length: 1500
        property double end: 0
        signal changed()
        function left() { return 0 }
    }
    Component { id: frameC; Frame { shell: stand } }
    Component { id: springC; Spring { seconds: 0.4 } }
    property var frame

    function init() {
        fake.available = true; fake.hidden = false; fake.playing = true; fake.title = "One"; fake.artist = "A"; fake.art = "image://p/1"; fake.icon = ""
        fake.length = 100000000; fake.place = 50000000
        stand.reduced = false; stand.dpr = 1; stand.always = false; stand.openPage = 0; stand.barShown = false; stand.glance = false; stand.countdown = timer
        stand.tab()
        frame = createTemporaryObject(frameC, tc, { width: 948, height: 372 })
        tryCompare(frame.song, "title", "One")
        tryCompare(cover(), "shown", "image://p/1")
        tryVerify(function () { return frame.song.cross.at === 1 })
    }
    function find(item, test, out) {
        out = out || []
        for (var i = 0; i < item.children.length; i++) {
            var c = item.children[i]
            if (test(c)) out.push(c)
            find(c, test, out)
        }
        return out
    }
    function cover() { return find(frame, function (c) { return c.tileShown !== undefined })[0] }
    function line() { return find(frame, function (c) { return c.fromRest !== undefined })[0] }

    // ---- the springs ----
    function test_exact_whatever_the_frames() {
        var even = { v: 0 }, odd = { v: 0 }, a = 0, b = 0
        for (var i = 0; i < 20; i++) a = M.calm(even, "v", a, 1, 0.5, 1 / 60)
        for (var k = 0; k < 10; k++) { b = M.calm(odd, "v", b, 1, 0.5, 0.0005); b = M.calm(odd, "v", b, 1, 0.5, 2 / 60 - 0.0005) }
        fuzzyCompare(a, b, 1e-9); fuzzyCompare(even.v, odd.v, 1e-9)
    }
    // half of the way after 0.268 of the duration, 90 % after 0.62, 99 % after 1.057, never past the end
    function test_table_of_the_spec() {
        var at = function (t) { var s = { v: 0 }; return M.calm(s, "v", 0, 1, 1, t) }
        fuzzyCompare(at(0.267), 0.5, 0.01); fuzzyCompare(at(0.619), 0.9, 0.01); fuzzyCompare(at(1.057), 0.99, 0.002)
        for (var t = 0; t < 3; t += 0.01) verify(at(t) <= 1)
    }
    function test_turns_round_with_its_speed() {
        var s = createTemporaryObject(springC, tc, { seen: true })
        s.to = 1
        for (var i = 0; i < 8; i++) s.step(1 / 60)
        var was = s.at, speed = s.vel.at
        verify(was > 0.3 && was < 0.95 && speed > 0)
        s.to = 0
        s.step(0.0001)
        verify(Math.abs(s.at - was) < 0.001 && Math.abs(s.vel.at - speed) < 0.1 * speed, "no jump in place or speed")
        var top = was
        for (var k = 0; k < 200 && s.at !== 0; k++) { var before = s.at; s.step(1 / 60); top = Math.max(top, s.at); verify(s.at >= 0) }
        verify(top < 1, "it does not go on to the end first")
        compare(s.at, 0)
    }
    function test_nothing_runs_when_it_has_arrived_or_is_not_seen() {
        var s = createTemporaryObject(springC, tc, { seen: false })
        s.to = 1
        compare(s.at, 1); compare(s.run.running, false)
        s.seen = true; s.to = 0
        verify(s.run.running)
        tryCompare(s, "at", 0); compare(s.run.running, false)
    }
    function test_first_step_is_one_frame_of_the_screen() {
        var s = createTemporaryObject(springC, tc, { seen: true, frameS: 1 / 144 })
        s.to = 1
        var want = M.calm({ v: 0 }, "v", 0, 1, 0.4, 1 / 144)
        tryVerify(function () { return s.at > 0 })
        verify(s.at < 0.9, "it began small")
        s.land(); s.start(0); s.first = true; s.step(s.frameS)
        fuzzyCompare(s.at, want, 0.03)
    }

    // ---- one object, at every point of the way ----
    function test_the_cover_is_one_object_and_never_outside_data() {
        return [1, 1.25, 1.5, 2].map(function (d) { return { tag: d * 100 + " %", dpr: d } })
    }
    function test_the_cover_is_one_object_and_never_outside(data) {
        stand.dpr = data.dpr
        stand.wantOpen = true
        compare(find(frame, function (c) { return c.tileShown !== undefined }).length, 1, "one cover")
        var last = null
        for (var i = 0; i <= 50; i++) {
            stand.p = i / 50
            var c = cover(), r = c.r
            verify(c.visible && c.opacity === 1, "there at p " + stand.p)
            verify(r.x > 0 && r.y >= 0 && r.x + r.width < frame.wall && r.y + r.height <= frame.depth, "inside at p " + stand.p + ": " + r + " in " + frame.wall + " x " + frame.depth)
            if (last) verify(r.width >= last.width && r.height >= last.height && r.x <= last.x && r.y <= last.y, "only grows at p " + stand.p)
            last = r
            // the words are cut off by nothing but the walls, and begin after the cover
            verify(frame.column > r.x + r.width, "the column is beside the cover at p " + stand.p)
            verify(Math.abs(r.x * data.dpr - Math.round(r.x * data.dpr)) < 1e-6 && Math.abs((r.y + r.height) * data.dpr - Math.round((r.y + r.height) * data.dpr)) < 1e-6)
        }
        // V9: from the left wall, 404 x 284
        fuzzyCompare(last.x, 1 / data.dpr, 1e-6); compare(last.y, 0); fuzzyCompare(last.width, 404, 1 / data.dpr); fuzzyCompare(last.height, 284, 1 / data.dpr)
    }
    // never an empty box: at each point the title of the tab or of the panel can be seen
    function test_words_all_the_way() {
        stand.wantOpen = true
        for (var i = 0; i <= 50; i++) {
            stand.p = i / 50
            var best = 0
            find(frame, function (c) { return c.textFormat !== undefined && c.text === "One" && c.visible }).forEach(function (t) {
                var o = 1
                for (var q = t; q && q !== frame; q = q.parent) o *= q.opacity
                best = Math.max(best, o)
                var right = t.mapToItem(frame, t.truncated ? t.width : t.contentWidth, 0).x
                verify(o < 0.02 || right <= frame.leftWall + frame.wall, "title inside at p " + stand.p + ": " + right)
            })
            verify(best > (stand.p < 0.12 || stand.p > 0.5 ? 0.5 : 0.02), "a title at p " + stand.p + ": " + best.toFixed(2))
        }
    }
    // From Home to another page the picture goes with its page, and back with it.
    function test_the_picture_belongs_to_home() {
        stand.open()
        compare(cover().opacity, 1); compare(cover().x, 0)
        stand.openPage = 1
        tryVerify(function () { return !cover().visible })
        verify(cover().x < 0, "to the left, where Home is")
        stand.openPage = 0
        tryVerify(function () { return cover().visible && cover().opacity === 1 && cover().x === 0 })
    }
    // Shut from another page the tab gets its picture back.
    function test_shut_from_another_page() {
        stand.openPage = 1; stand.open()
        tryVerify(function () { return !cover().visible })
        stand.p = 0.3; verify(cover().visible)
        stand.p = 0; compare(cover().opacity, 1)
    }
    // nothing of the panel hangs outside the shape on the way
    function test_parts_stay_inside() {
        stand.wantOpen = true
        var seen = {}
        for (var i = 0; i <= 50; i++) {
            stand.p = i / 50
            find(frame, function (c) { return c.lit !== undefined || c.label !== undefined && c.width > 0 }).forEach(function (c) {
                var o = 1; for (var q = c; q && q !== frame; q = q.parent) { o *= q.opacity; if (!q.visible) o = 0 }
                if (o < 0.05) return
                seen[c.label || "dial"] = true
                var at = c.mapToItem(frame, 0, 0)
                verify(at.x >= frame.leftWall && at.x + c.width <= frame.leftWall + frame.wall + 0.01, (c.label || "dial") + " between the walls at p " + stand.p)
                verify(at.y + c.height <= frame.depth + 15 + (o < 0.5 ? 20 : 0), (c.label || "dial") + " above the edge at p " + stand.p + ": " + at.y + " + " + c.height + " in " + frame.depth)
            })
        }
        compare(Object.keys(seen).sort().join(), "Crest in Settings,Next track,Pause,Previous track,dial", "all of them were looked at")
    }

    // ---- the line at rest is the tab's line ----
    function test_line_from_rest_to_tab() {
        stand.always = true
        stand.td = 0; stand.p = 0
        var l = line()
        verify(l.visible)
        var said = function () { var way = l.path(l.a, l.b); return [l.a, l.b, l.thick].concat(way.map(function (c) { return c.y }).filter(function (v, i, all) { return all.indexOf(v) === i })).join() }
        compare(said(), "374,574,3,1.5", "a flat line of three rows")
        compare(l.upTo, 474)
        stand.barShown = true
        compare(said(), "374,574,3,-1.5")
        stand.td = 32
        // on the edge of the tab: over the hill at the left, then flat; what is still to come is the edge itself
        var on = function () {
            compare([l.a, l.b, l.thick].join(), "346,609,2")
            var way = l.path(l.a, l.b)
            fuzzyCompare(way[0].x, 609, 1e-6); compare(way[0].y, 31); fuzzyCompare(way[way.length - 1].x, 346, 1e-6); compare(way[way.length - 1].y, 37)
            compare(l.path(480, 600).every(function (c) { return c.y === 31 }), true)
            verify(Math.abs(l.upTo - 346 - 263 * fake.place / fake.length) <= 0.5)
        }
        on()
        stand.always = false; stand.barShown = false
        on()
        stand.td = 0
        verify(!l.visible || !l.fromRest, "without the choice there is no line at rest")
    }

    // ---- one song after another ----
    function test_next_song() {
        frame.song.step(1)
        fake.title = "Two"; fake.artist = "B"; fake.art = "image://p/2"; fake.place = 0
        tryCompare(frame.song, "title", "Two")
        compare(frame.song.oldTitle, "One"); compare(frame.song.dir, 1)
        compare(cover().shown, "image://p/2", "cover and title change together")
        verify(frame.song.share > 0.2, "the line runs back, it does not jump: " + frame.song.share)
        tryVerify(function () { return frame.song.turn.at === 1 && frame.song.cross.at === 1 })
        compare(frame.song.share, 0)
    }
    function test_previous_comes_from_the_left() {
        frame.song.step(-1)
        fake.title = "Zero"
        tryCompare(frame.song, "title", "Zero")
        compare(frame.song.dir, -1)
    }
    function test_waits_for_the_cover_but_not_long() {
        cover().slow = true
        fake.title = "Two"; fake.art = "image://p/2"
        wait(100)
        compare(frame.song.title, "One", "the old song stays whole while the new cover is read")
        cover().arrive()
        tryCompare(frame.song, "title", "Two", 100)
        tryVerify(function () { return frame.song.turn.at === 1 })
        // one that takes too long: the title goes on alone, and no old cover stays under it
        fake.title = "Three"; fake.art = "image://p/3"
        tryCompare(frame.song, "title", "Three", 600)
        verify(!cover().ready)
        tryVerify(function () { return frame.song.turn.at === 1 })
        cover().arrive()
        tryCompare(cover(), "shown", "image://p/3")
        verify(frame.song.cross.at < 1, "it fades in")
        compare(frame.song.turn.at, 1, "and the words stand still")
        cover().slow = false
    }
    // The panel opens straight from the line: its first cover is read then. It is there at once, not through the tile.
    function test_first_cover_without_a_change() {
        stand.mapped = false
        cover().slow = true
        stand.mapped = true
        tryCompare(frame.song, "title", "One", 100)
        verify(!cover().ready)
        cover().arrive()
        tryCompare(cover(), "shown", "image://p/1")
        compare(frame.song.cross.at, 1)
        cover().slow = false
    }
    // From the line, with no tab out: the words are there from the first 90 ms on (p 0.3), and the cover before them.
    function test_words_from_the_line_too() {
        stand.always = true; stand.wantOpen = true; stand.td = 0
        for (var i = 3; i <= 50; i++) {
            stand.p = i / 50
            verify(cover().visible && cover().r.y + cover().r.height > 4, "the cover at p " + stand.p)
            if (i < 15) continue
            var got = find(frame, function (c) { return c.textFormat !== undefined && c.text === "One" && c.visible }).some(function (t) {
                var o = 1
                for (var q = t; q && q !== frame; q = q.parent) o *= q.opacity
                return o > 0.02 && t.mapToItem(frame, 0, t.height).y > 4
            })
            verify(got, "a title at p " + stand.p)
        }
    }
    function test_no_queue() {
        fake.title = "Two"; tryCompare(frame.song, "title", "Two")
        fake.title = "Three"; wait(10); fake.title = "Four"; wait(10); fake.title = "Five"
        var seen = []
        tryVerify(function () { var t = frame.song.title; if (seen.indexOf(t) < 0) seen.push(t); return t === "Five" })
        compare(seen.join(), "Two,Five")
    }
    function test_ten_quick_turns_of_the_page() {
        stand.open()
        stand.page.seen = true
        var last = stand.page.at
        for (var i = 0; i < 10; i++) {
            stand.openPage = i % 2 ? 0 : 1
            for (var k = 0; k < 3; k++) { stand.page.step(1 / 60); verify(Math.abs(stand.page.at - last) < 0.2); last = stand.page.at; verify(last >= 0 && last <= 1) }
        }
        stand.page.seen = false
    }
    // While titles are hidden nothing of them is kept, in no part of the frame.
    function test_nothing_is_kept_while_hidden() {
        fake.icon = "image://p/icon"; fake.title = "Secret"; tryCompare(frame.song, "title", "Secret")
        compare(cover().icon, "image://p/icon")
        fake.hidden = true
        compare([cover().next, cover().shown, cover().icon, frame.song.title, frame.song.oldTitle].join(""), "")
        verify(!line().told, "and no place in the song in the tab")
    }

    // ---- reduced motion ----
    function test_reduced_motion_moves_nothing() {
        stand.reduced = true
        stand.open()
        var items = find(frame, function (c) { return c.textFormat !== undefined })
        var places = function () { return find(frame, function (c) { return c.textFormat !== undefined && c.visible && c.text === "One" }).map(function (t) { return t.mapToItem(frame, 0, 0).x }).join() }
        var was = places()
        fake.title = "Two"
        tryCompare(frame.song, "title", "Two")
        for (var i = 0; i < 12; i++) {
            var now = places()
            verify(now === "" || now === was, "the old title does not travel: " + now + " / " + was)
            compare(cover().shift, 0)
            wait(16)
        }
        var s = createTemporaryObject(springC, tc, { seen: true, plain: true, plainMs: 150 })
        s.to = 1
        compare(s.place, 1, "places jump")
        for (var k = 0; k < 9; k++) s.step(1 / 60)
        compare(s.at, 1, "and the fade is over after 150 ms")
    }
}
