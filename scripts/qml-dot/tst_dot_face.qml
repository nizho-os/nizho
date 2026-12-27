import QtQuick
import QtTest
import "../qml/WidgetPx.js" as DotPx
import "E2Expected.js" as E2
import "../../desktop/plasma-dot-analogclock/contents/ui/face.js" as Face
import "../../desktop/plasma-dot-common"

// The analog clock face against analog-e2.py's own circles (E2Expected.js, generated once from the script) at
// fixed times, in both sizes: the maths must match the script, and the rendered pixels must show each dot in the
// colour of the last circle drawn over it.
TestCase {
    name: "DotFace"
    width: 900
    height: 500
    when: windowShown
    visible: true

    readonly property var times: [[4, 32], [12, 0], [3, 15], [9, 45], [6, 30]]
    readonly property var palette: ({ fg: "#00ff00", sub: "#0000ff", tick: "#ff0000" })
    readonly property var klass: ({ f: "fg", s: "sub", k: "tick" })
    readonly property color backdrop: "#ff00ff"

    Component {
        id: stageC
        Item {
            property int size: 152
            property int hours: 4
            property int minutes: 32
            width: DotPx.stage(size + 16, Screen.devicePixelRatio); height: DotPx.stage(size + 16, Screen.devicePixelRatio)
            Rectangle { anchors.fill: parent; color: "#ff00ff" }
            DotCells {
                x: 8; y: 8
                dots: Face.dots(parent.size, parent.hours, parent.minutes)
                colors: ({ fg: "#00ff00", sub: "#0000ff", tick: "#ff0000" })
            }
        }
    }

    function test_the_maths_equal_the_script() {
        var sizes = [152, 360]
        for (var a = 0; a < 2; a++) {
            for (var b = 0; b < times.length; b++) {
                var S = sizes[a], t = times[b]
                var want = E2.circles[S + ":" + t[0] + ":" + t[1]]
                var got = Face.dots(S, t[0], t[1])
                compare(got.length, want.length, S + " " + t)
                for (var i = 0; i < want.length; i++) {
                    // The script prints two decimals.
                    fuzzyCompare(got[i].x, want[i][0], 0.006, "x " + i)
                    fuzzyCompare(got[i].y, want[i][1], 0.006, "y " + i)
                    fuzzyCompare(got[i].d, want[i][2] * 2, 1e-9, "d " + i)
                    compare(got[i].c, klass[want[i][3]], "class " + i)
                }
            }
        }
    }

    function test_hours_past_twelve_match_the_twelve_hour_face() {
        compare(JSON.stringify(Face.dots(152, 16, 32)), JSON.stringify(Face.dots(152, 4, 32)))
    }

    function test_marks_12_3_6_9_are_strongest_and_ticks_are_smallest() {
        var d = Face.dots(152, 4, 32)
        for (var i = 0; i < 60; i++) {
            if (i % 15 === 0) compare(d[i].d, 8, "main " + i)
            else if (i % 5 === 0) compare(d[i].d, 6, "hour mark " + i)
            else compare(d[i].d, 3, "minute tick " + i)
        }
        // No second hand: after the 60 marks come only the two hands, all fg.
        compare(d.slice(60).every(function (x) { return x.c === "fg" }), true)
    }

    function test_the_minute_hand_reaches_the_ring_and_the_hour_hand_is_short() {
        var d = Face.dots(152, 12, 0), c = 76, far = 0
        for (var i = 60; i < d.length; i++) {
            fuzzyCompare(d[i].x, c, 1e-6)   // 12:00, both hands point up
            far = Math.max(far, c - d[i].y)
        }
        verify(far > 60 && far <= 68, "minute tip " + far)
        verify(d[d.length - 1].d >= 9, "hour hand is heavy")
    }

    function paintedClass(circles, cx, cy) {
        var c = null
        for (var i = 0; i < circles.length; i++) {
            var q = circles[i]
            if (Math.hypot(cx - q[0], cy - q[1]) <= q[2] - 0.8) c = q[3]
        }
        return c
    }

    function pixels(S, t) {
        var s = createTemporaryObject(stageC, this, { size: S, hours: t[0], minutes: t[1] })
        verify(s)
        waitForRendering(s)
        var img = grabImage(s), want = E2.circles[S + ":" + t[0] + ":" + t[1]]
        var checked = 0
        for (var i = 0; i < want.length; i++) {
            var q = want[i]
            if (q[2] < 1.4) continue
            var cls = paintedClass(want, q[0], q[1])
            // The pixel at the middle of the dot as DotCells snaps it: the first whole pixel of the dot plus half its size.
            var dpr = Screen.devicePixelRatio, dDev = Math.max(1, Math.round(q[2] * 2 * dpr))
            var X = Math.round((8 + q[0]) * dpr - dDev / 2) + Math.floor(dDev / 2)
            var Y = Math.round((8 + q[1]) * dpr - dDev / 2) + Math.floor(dDev / 2)
            var p = DotPx.dev(img, X, Y)
            verify(DotPx.same(p, palette[klass[cls]]), S + " " + t + " dot " + i + " expected " + klass[cls] + ", got " + DotPx.text(p))
            checked++
        }
        verify(checked >= 60)
        verify(DotPx.same(DotPx.px(img, 8 + 2, 8 + 2, Screen.devicePixelRatio), backdrop), "corner is backdrop")
    }

    function test_pixels_at_fixed_times_standard() { for (var i = 0; i < times.length; i++) pixels(152, times[i]) }
    function test_pixels_at_fixed_times_large() { for (var i = 0; i < times.length; i++) pixels(360, times[i]) }
}
