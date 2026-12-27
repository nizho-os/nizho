import QtQuick
import QtTest
import "../../desktop/plasma-dot-timer/contents/ui"

TestCase {
    name: "DotTimerModel"
    readonly property double t0: new Date(2026, 11, 19, 16, 32, 0).getTime()
    readonly property int min: 60000

    Component { id: modelC; TimerModel { live: false; property int finishedCount: 0; property int savedCount: 0
        onFinished: finishedCount++; onChanged: savedCount++ } }

    function make() {
        var m = createTemporaryObject(modelC, this)
        verify(m)
        m.now = t0
        return m
    }

    function test_a_full_run_sends_one_finished_signal_and_saves_each_change() {
        var m = make()
        m.press()
        compare(m.mode, "running")
        compare(m.left, 25 * min)
        m.now = t0 + 10 * min; m.tick()
        compare(m.left, 15 * min)
        compare(m.finishedCount, 0)
        m.now = t0 + 25 * min; m.tick()
        compare(m.mode, "done")
        compare(m.finishedCount, 1)
        m.now = t0 + 26 * min; m.tick()
        compare(m.finishedCount, 1)
        verify(m.savedCount >= 2)
        m.press()
        compare(m.mode, "idle")
    }
    function test_nobody_looking_means_a_wake_every_30_seconds_and_one_at_the_end() {
        var m = make()
        m.press()
        compare(m.ticker.interval, 1000)
        m.shown = false
        compare(m.ticker.interval, 30000)
        m.now = t0 + 25 * min - 4000
        compare(m.ticker.interval, 4020)
        m.now = t0 + 25 * min - 1
        compare(m.ticker.interval, 250)
        m.shown = true
        compare(m.ticker.interval, 1000)
    }
    function test_setting_the_length_only_works_while_idle() {
        var m = make()
        m.step(1, 5)
        compare(m.lengthMin, 30)
        compare(m.left, 30 * min)
        m.press()
        m.step(1, 5)
        compare(m.lengthMin, 30)
        m.press()
        m.step(-1, 5)
        compare(m.lengthMin, 30)
    }
    function test_pause_keeps_the_time_left_and_reset_only_when_paused_or_done() {
        var m = make()
        m.press()
        m.now = t0 + 5 * min
        m.press()
        compare(m.mode, "paused")
        compare(m.left, 20 * min)
        m.now = t0 + 500 * min
        compare(m.left, 20 * min)
        m.reset()
        compare(m.mode, "idle")
        compare(m.left, 25 * min)
        m.press()
        m.reset()
        compare(m.mode, "running")
    }
    function test_load_finds_a_timer_that_ended_while_the_desktop_was_off_and_notifies_once() {
        var m = make()
        m.now = t0 + 100 * min
        m.load({ mode: "running", lengthMin: 25, endEpoch: t0 + 25 * min, remainingMs: 0, notified: false })
        compare(m.mode, "done")
        compare(m.finishedCount, 1)
        compare(m.current.notified, true)
        compare(m.current.endEpoch, t0 + 25 * min)
        m.tick()
        compare(m.finishedCount, 1)
    }
    function test_load_of_a_timer_still_running_keeps_its_absolute_end() {
        var m = make()
        m.now = t0 + 10 * min
        m.load({ mode: "running", lengthMin: 25, endEpoch: t0 + 25 * min, remainingMs: 0, notified: false })
        compare(m.mode, "running")
        compare(m.left, 15 * min)
        compare(m.finishedCount, 0)
    }
    function test_load_of_a_finished_and_notified_timer_does_not_notify_again() {
        var m = make()
        m.load({ mode: "done", lengthMin: 25, endEpoch: t0, remainingMs: 0, notified: true })
        compare(m.mode, "done")
        compare(m.finishedCount, 0)
    }
    function test_a_clock_moved_5h30_back_never_shows_more_than_the_length_and_forward_ends_it_with_one_signal() {
        var m = make()
        m.press()
        m.now = t0 - 330 * min; m.tick()
        compare(m.mode, "running")
        compare(m.left, 25 * min)
        var n = make()
        n.press()
        n.now = t0 + 330 * min; n.tick()
        compare(n.mode, "done")
        compare(n.current.late, true)
        compare(n.finishedCount, 1)
        n.tick()
        compare(n.finishedCount, 1)
    }
}
