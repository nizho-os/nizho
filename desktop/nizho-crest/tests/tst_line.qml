import QtQuick
import QtTest
import "../qml/looks/nizho"

// The line at rest (Rest=always) on a stand-in for the media service: sizes on whole device pixels, what it
// tells and does not tell, and that nothing runs on a clock while nothing moves.
TestCase {
    id: tc
    name: "Line"
    visible: true
    when: windowShown
    width: 204
    height: 4

    Look { id: lk }

    QtObject {
        id: fake
        property bool live: false
        property bool hidden: false
        property bool playing: true
        property real length: 200000000
        property bool hasPosition: true
        property real where: 50000000
        property int reads: 0
        signal positionChanged()
        function position() { reads++; return where }
    }
    QtObject {
        id: host
        readonly property var look: lk
        readonly property var media: fake
        property real dpr: 1
        property bool onBar: false
        property bool visible: true
        property bool low: false
    }
    Component { id: lineC; Line { shell: host; width: lk.line.winW; height: lk.line.winH } }

    function init() {
        fake.live = false; fake.hidden = false; fake.playing = true; fake.length = 200000000; fake.hasPosition = true
        fake.where = 50000000; fake.reads = 0
        host.dpr = 1; host.onBar = false; host.visible = true; host.low = false
    }
    // the drawn rectangles: rim, line, played part, gap
    function parts(l) {
        var out = []
        for (var i = 0; i < l.children.length; i++) if (l.children[i].color !== undefined) out.push(l.children[i])
        return out
    }
    function running(l) {
        for (var i = 0; i < l.resources.length; i++) if (l.resources[i].triggeredOnStart !== undefined) return l.resources[i]
        return null
    }

    function test_whole_pixels_data() {
        return [{ tag: "100 %", dpr: 1 }, { tag: "125 %", dpr: 1.25 }, { tag: "150 %", dpr: 1.5 }, { tag: "175 %", dpr: 1.75 }, { tag: "200 %", dpr: 2 }]
    }
    function test_whole_pixels(d) {
        host.dpr = d.dpr
        compare(lk.line.winW * d.dpr % 1, 0, "the window is whole device pixels wide")
        compare(lk.line.winH * d.dpr % 1, 0)
        fake.live = true
        var l = createTemporaryObject(lineC, tc)
        for (var i = 0; i < 2; i++) {
            fake.live = i === 1
            parts(l).filter(function (r) { return r.visible }).forEach(function (r) {
                [r.x, r.y, r.width, r.height].forEach(function (v) { fuzzyCompare(v * d.dpr, Math.round(v * d.dpr), 1e-6) })
                verify(r.x >= 0 && r.x + r.width <= l.width && r.y >= 0 && r.y + r.height <= l.height, "inside its window")
            })
        }
    }

    function same(a, b) { return "" + a === "" + b }   // a blended colour has more digits than a pixel
    // As it is drawn, at 100 % (test-crest-bar-live.py looks at the other scales): line, then rim.
    function test_drawn_pixels() {
        var l = createTemporaryObject(lineC, tc), im = grabImage(l)
        for (var y = 0; y < 4; y++) verify(same(im.pixel(102, y), y < 3 ? lk.ink2 : lk.face), "row " + y + " is " + im.pixel(102, y))
        host.onBar = true
        im = grabImage(l)
        verify(!same(im.pixel(102, 0), lk.ink2), "on the bar the line is at the lower edge")
        for (y = 1; y < 4; y++) verify(same(im.pixel(102, y), lk.ink2))
    }

    function test_nothing_plays() {
        var l = createTemporaryObject(lineC, tc), r = parts(l)
        compare(r[1].width, 96); compare(r[1].height, 3); compare(r[1].x, 54)
        compare(r[0].width, 98); compare(r[0].height, 4); verify(r[0].visible)
        verify(!r[2].visible && !r[3].visible)
        verify(!running(l).running, "no timer")
        compare(fake.reads, 0)
        host.onBar = true
        verify(!r[0].visible, "on the bar there is no rim")
        compare(r[1].y + r[1].height, l.height, "it ends where the bar ends")
        compare(r[1].topLeftRadius, 2); compare(r[1].bottomLeftRadius, 0)
    }

    function test_the_part_played() {
        fake.live = true
        var l = createTemporaryObject(lineC, tc), r = parts(l)
        compare(r[1].width, 200)
        compare(r[2].width, 50); compare(r[2].color, lk.accent)
        compare(r[3].x, r[1].x + 50); compare(r[3].width, 2); compare(r[3].color, lk.face)
        verify(running(l).running)
        compare(running(l).interval, 1000)      // 200 s over 200 px
        fake.length = 400000000
        compare(running(l).interval, 2000)      // never more than one step a pixel
        fake.length = 20000000
        compare(running(l).interval, 1000)      // and never more than one a second
        fake.length = 200000000
        fake.playing = false
        verify(!running(l).running, "paused: it stays where it is, without a timer")
        compare(r[2].width, 50)
        fake.playing = true
        host.visible = false
        verify(!running(l).running, "not seen (covered): no timer")
    }

    // The battery is low: one colour, no place in the song and no timer; the charger is in: as before.
    function test_low_battery() {
        var l = createTemporaryObject(lineC, tc), r = parts(l)
        host.low = true
        compare(r[1].width, 96); compare(r[1].color, lk.warn)
        fake.live = true
        compare(r[1].width, 200); compare(r[1].color, lk.warn)
        verify(!r[2].visible && !r[3].visible && !running(l).running)
        host.low = false
        compare(r[1].color, lk.ink2); compare(r[2].width, 50)
    }

    function test_what_it_must_not_tell() {
        fake.live = true; fake.hidden = true
        var l = createTemporaryObject(lineC, tc), r = parts(l)
        compare(r[1].width, 200, "something plays")
        verify(!r[2].visible && !r[3].visible && !running(l).running, "no position while titles are hidden")
        compare(fake.reads, 0)
        fake.hidden = false; fake.length = 0
        verify(!r[2].visible && !running(l).running, "no length: the whole line in one colour")
        fake.length = 200000000; fake.hasPosition = false
        verify(!r[2].visible && !running(l).running)
        fake.hasPosition = true
        compare(r[2].width, 50)
        fake.where = 999000000000
        fake.positionChanged()
        compare(r[2].width, 200); verify(!r[3].visible, "a place beyond the end ends at the end")
    }
}
