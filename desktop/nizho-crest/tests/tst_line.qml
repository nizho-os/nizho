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
    height: 8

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
        property bool shown: true
        property bool low: false
    }
    Component { id: lineC; Line { shell: host; width: lk.line.winW; height: lk.line.winH } }

    function init() {
        fake.live = false; fake.hidden = false; fake.playing = true; fake.length = 200000000; fake.hasPosition = true
        fake.where = 50000000; fake.reads = 0
        host.dpr = 1; host.onBar = false; host.shown = true; host.low = false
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
        verify(!same(im.pixel(102, 4), lk.face), "nothing below the rim")
        // On the bar: the bar ends after row 3. The line ends there, and the rim parts it from the window below.
        host.onBar = true
        im = grabImage(l)
        verify(!same(im.pixel(102, 0), lk.ink2) && !same(im.pixel(102, 0), lk.face), "the bar's own row")
        for (y = 1; y < 4; y++) verify(same(im.pixel(102, y), lk.ink2), "row " + y + " is " + im.pixel(102, y))
        verify(same(im.pixel(102, 4), lk.face), "the rim is " + im.pixel(102, 4))
        verify(!same(im.pixel(102, 5), lk.face))
    }
    function light(c) {
        var f = function (v) { return v <= 0.04045 ? v / 12.92 : Math.pow((v + 0.055) / 1.055, 2.4) }
        return 0.2126 * f(c.r) + 0.7152 * f(c.g) + 0.0722 * f(c.b)
    }
    // Whatever lies below the bar, the line is told from what touches it.
    function test_contrast_of_line_and_rim() {
        var looks = [["#faf9f6", "#1a1d1c"], ["#171a19", "#f1f0ec"]]
        for (var i = 0; i < 2; i++) {
            var face = Qt.color(looks[i][0]), ink = Qt.color(looks[i][1])
            var line = Qt.rgba(face.r + (ink.r - face.r) * 0.66, face.g + (ink.g - face.g) * 0.66, face.b + (ink.b - face.b) * 0.66, 1)
            var a = light(face) + 0.05, b = light(line) + 0.05, ratio = Math.max(a, b) / Math.min(a, b)
            verify(ratio >= 4.5, "look " + i + ": " + ratio.toFixed(1))
        }
    }

    function test_nothing_plays() {
        var l = createTemporaryObject(lineC, tc), r = parts(l)
        compare(r[1].width, 96); compare(r[1].height, 3); compare(r[1].x, 54)
        compare(r[0].width, 98); compare(r[0].height, 4); verify(r[0].visible)
        verify(!r[2].visible && !r[3].visible)
        verify(!running(l).running, "no timer")
        compare(fake.reads, 0)
        host.onBar = true
        verify(r[0].visible, "on the bar too it has its rim")
        compare(r[1].y + r[1].height, lk.line.boxH, "it ends where the bar ends")
        compare(r[0].y + r[0].height, lk.line.boxH + 1, "and the rim lies below that edge")
        compare(r[1].topLeftRadius, 2); compare(r[1].bottomLeftRadius, 2)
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
        host.shown = false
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
