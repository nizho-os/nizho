import QtQuick
import QtTest
import "../../desktop/plasma-dot-timer/contents/ui/text.js" as R

TestCase {
    name: "DotTimerText"

    function i18n(s) {
        var args = Array.prototype.slice.call(arguments, 1)
        return s.replace(/%(\d)/g, function (m, n) { return args[n - 1] })
    }
    function i18np(one, many, n) { return i18n(n === 1 ? one : many, n) }
    readonly property double t0: new Date(2026, 11, 19, 16, 32, 0).getTime()
    readonly property int min: 60000

    function test_length_is_one_to_ninety_nine_minutes_a_step_each() {
        compare(R.stepLength(25, 1), 26)
        compare(R.stepLength(25, -1), 24)
        compare(R.stepLength(99, 1), 99)
        compare(R.stepLength(1, -1), 1)
        compare(R.stepLength(25, 1, 5), 30)
        compare(R.stepLength(3, -1, 10), 1)
        compare(R.fresh(500).lengthMin, 99)
        compare(R.fresh(0).lengthMin, 1)
    }
    function test_press_starts_pauses_resumes_and_the_end_is_an_absolute_time() {
        var s = R.fresh(25)
        compare(R.remaining(s, t0), 25 * min)
        s = R.press(s, t0)
        compare(s.mode, "running")
        compare(s.endEpoch, t0 + 25 * min)
        compare(R.remaining(s, t0 + 60000), 24 * min)
        s = R.press(s, t0 + 10 * min)
        compare(s.mode, "paused")
        compare(s.remainingMs, 15 * min)
        compare(R.remaining(s, t0 + 999 * min), 15 * min)   // paused: the clock does not matter
        s = R.press(s, t0 + 20 * min)
        compare(s.mode, "running")
        compare(s.endEpoch, t0 + 35 * min)
    }
    function test_sleep_does_not_change_when_it_ends() {
        var s = R.press(R.fresh(25), t0)
        // The machine sleeps for ten minutes: the time left is still end minus the clock.
        compare(R.remaining(s, t0 + 15 * min), 10 * min)
        compare(R.tick(s, t0 + 15 * min).mode, "running")
        // Slept past the end: done, and the end time shown is the end, not the moment it woke.
        var d = R.tick(s, t0 + 26 * min)
        compare(d.mode, "done")
        compare(d.endEpoch, t0 + 25 * min)
        compare(R.foot(d, false, false, i18n), "DONE AT 16:57")   // found within 2 minutes of its end: the time is true
        // Found much later (a long sleep, or the clock moved): it says only DONE, never a time that may be wrong.
        var late = R.tick(s, t0 + 40 * min)
        compare(late.mode, "done")
        compare(R.foot(late, false, false, i18n), "DONE")
        compare(R.notificationText(late, false, i18n), "Focus timer finished")
    }
    // A clock change (the Nokia's RTC was 5 h 30 out) must not show a time beyond the length, or a wrong end time.
    function test_the_clock_corrected_5h30_back_never_shows_more_than_the_length() {
        var s = R.press(R.fresh(25), t0)
        var back = t0 - 330 * min
        compare(R.remaining(s, back), 25 * min)             // capped at the length, not 355 minutes
        compare(R.clockText(R.remaining(s, back)), "25:00")
        var t = R.tick(s, back)
        compare(t.mode, "running")
        compare(R.remaining(t, back), 25 * min)             // re-based: it ends one length after the new clock
        compare(t.endEpoch, back + 25 * min)
        compare(R.tick(t, back + 10 * min).mode, "running")
        compare(R.remaining(R.restore({ mode: "running", lengthMin: 25, endEpoch: t0 + 25 * min }, back), back), 25 * min)
    }
    function test_the_clock_corrected_5h30_forward_is_done_without_a_wrong_time() {
        var s = R.press(R.fresh(25), t0)
        var fwd = t0 + 330 * min
        var d = R.tick(s, fwd)
        compare(d.mode, "done")
        compare(R.foot(d, false, false, i18n), "DONE")
        compare(R.caption(d, i18n), "FOCUS TIMER · DONE")
        compare(R.accessibleName(d, fwd, false, i18n, i18np), "Focus timer, done")
        // Saved as done, still late after a restart of the desktop.
        var back = R.restore({ mode: "done", lengthMin: 25, endEpoch: t0 + 25 * min, notified: true, late: true }, fwd)
        compare(R.foot(back, false, false, i18n), "DONE")
    }
    function test_done_goes_back_to_idle_with_the_same_length() {
        var d = R.tick(R.press(R.fresh(25), t0), t0 + 26 * min)
        var i = R.press(d, t0 + 27 * min)
        compare(i.mode, "idle")
        compare(i.lengthMin, 25)
    }
    function test_only_idle_can_be_set_and_only_paused_or_done_reset() {
        var idle = R.fresh(25), run = R.press(idle, t0), paused = R.press(run, t0 + min)
        verify(R.canSet(idle) && !R.canSet(run) && !R.canSet(paused))
        verify(!R.canReset(idle) && !R.canReset(run) && R.canReset(paused))
        compare(R.reset(run).mode, "running")
        compare(R.reset(paused).mode, "idle")
        compare(R.reset(paused).lengthMin, 25)
    }
    function test_restore_after_a_restart_of_the_desktop() {
        var saved = { mode: "running", lengthMin: 25, endEpoch: t0 + 25 * min, remainingMs: 0, notified: false }
        var s = R.restore(saved, t0 + 5 * min)
        compare(s.mode, "running")
        compare(R.remaining(s, t0 + 5 * min), 20 * min)
        s = R.restore(saved, t0 + 30 * min)
        compare(s.mode, "done")
        compare(s.notified, false)
        s = R.restore({ mode: "done", lengthMin: 25, endEpoch: t0 + 25 * min, remainingMs: 0, notified: true }, t0 + 99 * min)
        compare(s.mode, "done")
        compare(s.notified, true)
        s = R.restore({ mode: "paused", lengthMin: 25, endEpoch: 0, remainingMs: 7 * min, notified: false }, t0)
        compare(s.mode, "paused")
        compare(s.remainingMs, 7 * min)
    }
    function test_nothing_odd_is_believed() {
        compare(R.restore({ mode: "running", lengthMin: 25, endEpoch: 0 }, t0).mode, "idle")
        compare(R.restore({ mode: "paused", lengthMin: 25, remainingMs: 0 }, t0).mode, "idle")
        compare(R.restore({ mode: "bogus", lengthMin: 25 }, t0).mode, "idle")
        compare(R.restore({}, t0).lengthMin, 25)
        compare(R.restore({ mode: "idle", lengthMin: -4 }, t0).lengthMin, 25)
        compare(R.restore({ mode: "paused", lengthMin: 25, remainingMs: 1e12 }, t0).remainingMs, 99 * min)
    }
    function test_clock_text_rounds_up_to_the_second() {
        compare(R.clockText(25 * min), "25:00")
        compare(R.clockText(25 * min - 1), "25:00")
        compare(R.clockText(24 * min + 59000), "24:59")
        compare(R.clockText(1), "00:01")
        compare(R.clockText(0), "00:00")
        compare(R.clockText(-5), "00:00")
        compare(R.clockText(99 * min), "99:00")
        compare(R.clockText(5 * min + 7000), "05:07")
    }
    function test_time_of_day_follows_the_systems_12_or_24_hour_style() {
        var d = new Date(2026, 11, 19, 16, 57).getTime()
        compare(R.timeOfDay(d, false), "16:57")
        compare(R.timeOfDay(d, true), "4:57 PM")
        compare(R.timeOfDay(new Date(2026, 11, 19, 0, 5).getTime(), true), "12:05 AM")
        compare(R.timeOfDay(new Date(2026, 11, 19, 12, 0).getTime(), true), "12:00 PM")
        compare(R.timeOfDay(new Date(2026, 11, 19, 0, 5).getTime(), false), "00:05")
        compare(R.timeOfDay(new Date(2026, 11, 19, 9, 3).getTime(), false), "09:03")
    }
    function test_words() {
        var run = R.press(R.fresh(25), t0)
        compare(R.caption(R.fresh(25), i18n), "FOCUS TIMER")
        compare(R.caption(run, i18n), "FOCUS TIMER · RUNNING")
        compare(R.caption(R.press(run, t0), i18n), "FOCUS TIMER · PAUSED")
        compare(R.caption(R.tick(run, t0 + 30 * min), i18n), "FOCUS TIMER · DONE")
        compare(R.foot(R.fresh(25), false, false, i18n), "CLICK TO START")
        compare(R.foot(R.fresh(25), true, false, i18n), "SPACE STARTS")
        compare(R.foot(run, false, false, i18n), "ENDS 16:57")
        compare(R.foot(run, false, true, i18n), "ENDS 4:57 PM")
        compare(R.foot(R.press(run, t0), false, false, i18n), "CLICK TO RESUME")
        compare(R.foot(R.press(run, t0), true, false, i18n), "SPACE RESUMES")
        compare(R.notificationText(R.tick(run, t0 + 26 * min), false, i18n), "Done at 16:57")
    }
    function test_every_caption_and_foot_fits_the_tile_at_the_narrowest_label_scale() {
        // At 125 % a label cell is 2.4 px, so 21 characters fit the tile's 360 px. Every line must be that short.
        var run = R.press(R.fresh(25), t0), lines = []
        var states = [R.fresh(25), run, R.press(run, t0), R.tick(run, t0 + 26 * min), R.tick(run, t0 + 90 * min)]
        for (var i = 0; i < states.length; i++) {
            lines.push(R.caption(states[i], i18n))
            for (var f = 0; f < 2; f++)
                for (var h = 0; h < 2; h++)
                    lines.push(R.foot(states[i], f === 1, h === 1, i18n))
        }
        for (var j = 0; j < lines.length; j++)
            verify(lines[j].length <= 21, lines[j] + " is " + lines[j].length)
    }
    function test_the_screen_reader_name_changes_with_the_state_not_with_the_seconds() {
        var run = R.press(R.fresh(25), t0)
        compare(R.accessibleName(run, t0, false, i18n, i18np), R.accessibleName(run, t0 + 30000, false, i18n, i18np))
        compare(R.accessibleName(run, t0, false, i18n, i18np), "Focus timer, running, ends at 16:57")
        compare(R.accessibleName(R.fresh(1), t0, false, i18n, i18np), "Focus timer, 1 minute")
        compare(R.accessibleName(R.fresh(25), t0, false, i18n, i18np), "Focus timer, 25 minutes")
        compare(R.accessibleName(R.press(run, t0), t0, false, i18n, i18np), "Focus timer, paused")
        compare(R.accessibleDescription(run, t0 + 30000, i18np), "25 minutes left")
        compare(R.accessibleDescription(run, t0 + 61000, i18np), "24 minutes left")
        compare(R.accessibleDescription(R.fresh(25), t0, i18np), "")
    }
}
