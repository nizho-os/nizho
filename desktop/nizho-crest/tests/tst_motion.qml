import QtQuick
import QtTest
import "../qml/Motion.js" as M

TestCase {
    name: "Motion"

    // run a tween for `ms` in 1/60 s steps; returns the last value
    function run(st, key, target, dur, curve, ms) {
        var v = 0
        for (var t = 0; t < ms - 1e-9; t += 1000 / 60) v = M.tween(st, key, target, dur, curve, 1 / 60)
        return v
    }

    function test_endpoints() {
        var st = {}
        M.tween(st, "a", 1, 200, "linear", 0)
        compare(st.a.v, 0, "starts at the seed value")
        compare(run(st, "a", 1, 200, "linear", 600), 1, "ends exactly on the target")
        verify(M.tweenDone(st, "a", 200))
        compare(run(st, "a", 1, 200, "linear", 100), 1, "stays on the target")
        // zero duration lands at once
        var z = {}
        compare(M.tween(z, "k", 5, 0, "decelerate", 1 / 60), 5)
    }

    function test_seed() {
        var st = {}
        M.tweenSet(st, "a", 0.4)
        compare(M.tween(st, "a", 0.4, 200, "decelerate", 1 / 60), 0.4, "no move when seeded on the target")
        verify(M.tweenDone(st, "a", 200))
    }

    function test_reversal_no_jump() {
        var st = {}
        run(st, "a", 1, 300, "decelerate", 120)
        var before = st.a.v
        verify(before > 0.2 && before < 1, "mid-flight: " + before)
        // reverse: the new move covers only the distance left (`before`), so it takes that share of 300 ms.
        // The first value is the current value moved by one frame of that shorter move, no more.
        var oneFrame = before * M.ease("decelerate", (1000 / 60) / (300 * before))
        var first = M.tween(st, "a", 0, 300, "decelerate", 1 / 60)
        fuzzyCompare(before - first, oneFrame, 1e-9, "one frame of the new move: " + before + " -> " + first)
        verify(first <= before, "moves toward the new target")
        // a second reversal, right after, is also continuous
        var dist2 = 1 - first
        var f1 = M.tween(st, "a", 1, 300, "decelerate", 1 / 60)
        fuzzyCompare(f1 - first, dist2 * M.ease("decelerate", (1000 / 60) / (300 * dist2)), 1e-9, "second reversal: " + first + " -> " + f1)
        // and the move still ends on the target
        compare(run(st, "a", 1, 300, "decelerate", 1000), 1)
    }

    // A reversal takes time in proportion to the distance it has left, never the full duration again.
    function test_reversal_time_is_proportional() {
        var st = {}
        run(st, "a", 1, 260, "linear", 2000 / 60)   // two frames in: about 13 % of the way
        var before = st.a.v
        fuzzyCompare(before, 2000 / 60 / 260, 1e-9)
        var ms = 0, v = before
        while (v > 0 && ms < 400) { v = M.tween(st, "a", 0, 260, "linear", 1 / 60); ms += 1000 / 60 }
        var want = before * 260
        verify(ms <= want + 1000 / 60 + 0.01, "back to 0 in about " + want + " ms, took " + ms)
        verify(M.tweenDone(st, "a", 260))
        // a reversal near the end takes nearly the full time
        var s2 = {}
        run(s2, "a", 1, 260, "linear", 234)          // 90 % of the way
        ms = 0; v = s2.a.v
        while (v > 0 && ms < 600) { v = M.tween(s2, "a", 0, 260, "linear", 1 / 60); ms += 1000 / 60 }
        verify(ms > 234 - 1000 / 60 && ms < 234 + 2 * 1000 / 60, "back from 90 % in about 234 ms, took " + ms)
    }

    // A move that is a re-seed or starts partway keeps the full-move reference.
    function test_seed_keeps_the_longest_move() {
        var st = {}
        run(st, "a", 1, 200, "linear", 400)
        M.tweenSet(st, "a", 0.5)
        var ms = 0, v = 0.5
        while (v < 1 && ms < 600) { v = M.tween(st, "a", 1, 200, "linear", 1 / 60); ms += 1000 / 60 }
        verify(ms <= 100 + 2 * 1000 / 60, "half the span takes half the time, took " + ms)
    }

    function test_elapsed_kept() {
        var st = {}
        run(st, "a", 1, 300, "linear", 150)
        var t0 = st.a.t
        M.tween(st, "a", 1, 300, "linear", 1 / 60)
        verify(st.a.t > t0, "elapsed time keeps counting while the target holds")
        fuzzyCompare(st.a.v, 0.5, 0.06, "linear halfway at half the time")
    }

    function test_decelerate_shape() {
        compare(M.ease("decelerate", 0), 0)
        compare(M.ease("decelerate", 1), 1)
        var prev = 0, prevStep = 1e9
        for (var i = 1; i <= 20; i++) {
            var x = i / 20, y = M.ease("decelerate", x)
            verify(y > prev, "rises at " + x)
            var step = y - prev
            verify(step < prevStep + 1e-12, "slope only falls at " + x)   // concave: fast start, soft landing
            prev = y; prevStep = step
        }
        verify(M.ease("decelerate", 0.5) > 0.5, "more than half done at half the time")
        fuzzyCompare(M.ease("decelerate", 0.5), 0.875, 1e-9)
        compare(M.ease("linear", 0.3), 0.3)
        verify(M.ease("accelerate", 0.5) < 0.5)
    }

    function test_measure_durations() {
        var one = { swellMs: 120, openMs: 200, closeMs: 160, curve: "decelerate" }
        compare(M.measureMs(one, "swell"), 120)
        compare(M.measureMs(one, "close"), 160)
        compare(M.measureCurve(one), "decelerate")
        var two = { lineMs: 100, dropMs: 160 }
        compare(M.measureMs(two, "swell"), 260, "two phases run on one 260 ms clock")
        compare(M.measureMs(two, "open"), 260)
        compare(M.measureMs(two, "close"), 260)
        compare(M.measureCurve(two), "linear", "the look eases each phase itself")
    }
}
