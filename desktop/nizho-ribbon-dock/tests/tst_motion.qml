// Motion.js: the spring, its presets and the reduced-motion fade. Frames are fed by hand, so no clock is involved.
import QtQuick
import QtTest
import "../qml/Motion.js" as Motion

TestCase {
    name: "motion"

    // run a move of 100 from 0 at `fps`; returns { settledMs, peak }
    function run(preset, fps) {
        var s = { x: 0, v: 0 }, t = 0, peak = 0, dt = 1 / fps, last = -1
        while (t < 2.0) {
            var moving = Motion.step(s, 100, preset, dt, 0.5)
            t += dt
            peak = Math.max(peak, s.x)
            if (Math.abs(s.x - 100) >= 0.5) last = t
            if (!moving) return { settledMs: Math.round(last * 1000), peak: peak, rest: s.x }
        }
        return { settledMs: -1, peak: peak, rest: s.x }
    }

    function test_presets_settle_about_when_the_research_says() {
        // 100 px move, 0.5 px rest: Quick about 240 ms, Standard about 360 ms, Gentle about 500 ms (research, 19 Dec)
        var q = run(Motion.QUICK, 120), s = run(Motion.STANDARD, 120), g = run(Motion.GENTLE, 120)
        verify(q.settledMs > 200 && q.settledMs <= 270, "quick " + q.settledMs)
        verify(s.settledMs > 320 && s.settledMs <= 400, "standard " + s.settledMs)
        verify(g.settledMs > 450 && g.settledMs <= 560, "gentle " + g.settledMs)
        verify(q.peak <= 100.5 && s.peak <= 100.5 && g.peak <= 100.5, "critically damped: no overshoot")
        compare(q.rest, 100)
    }

    function test_frame_rate_does_not_change_the_result() {
        var a = run(Motion.QUICK, 144), b = run(Motion.QUICK, 60), c = run(Motion.QUICK, 30)
        verify(Math.abs(a.settledMs - b.settledMs) <= 20 && Math.abs(a.settledMs - c.settledMs) <= 40, a.settledMs + " " + b.settledMs + " " + c.settledMs)
    }

    function test_retarget_keeps_the_velocity() {
        var s = { x: 0, v: 0 }
        for (var i = 0; i < 6; i++) Motion.step(s, 100, Motion.QUICK, 1 / 120, 0.1)
        var v0 = s.v, x0 = s.x
        verify(v0 > 100, "it is moving")
        Motion.step(s, 0, Motion.QUICK, 1 / 120, 0.1)            // the pointer left: the target flips
        verify(s.x > x0, "it carries on a little in the old direction: no snap back, x " + x0 + " -> " + s.x)
        verify(s.v < v0 && s.v > 0, "and slows smoothly, v " + v0 + " -> " + s.v)
        for (var j = 0; j < 400; j++) if (!Motion.step(s, 0, Motion.QUICK, 1 / 120, 0.1)) break
        compare(s.x, 0)
    }

    function test_a_stalled_frame_is_capped() {
        var s = { x: 0, v: 0 }
        Motion.step(s, 100, Motion.QUICK, 5.0, 0.5)             // a 5 s gap counts as 50 ms
        verify(s.x > 0 && s.x <= 100, "x " + s.x)
    }

    function test_reduced_motion_is_a_150_ms_linear_fade() {
        var s = { x: 0, v: 0 }, t = 0
        for (; t < 75; t += 15) Motion.fade(s, 1, 0.015, 0.002)
        verify(Math.abs(s.x - 0.5) < 0.03, "half way at 75 ms: " + s.x)
        var moving = true, n = 0
        while (moving && n++ < 30) moving = Motion.fade(s, 1, 0.015, 0.002)
        compare(s.x, 1); compare(s.v, 0); verify(n <= 6, "done by about 150 ms")
    }
}
