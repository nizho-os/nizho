import QtQuick
import QtTest
import "../../desktop/plasma-widgets-common"
import "../../desktop/plasma-widgets-common/TimerMath.js" as TimerMath
import "../../desktop/plasma-widgets-common/MediaMath.js" as MediaMath
import "../../desktop/plasma-widgets-common/PrivacyMath.js" as PrivacyMath

// The parts of the shared data layer that need no Plasma: a switch, the countdown, covers and capture history.
TestCase {
    name: "RibbonData"

    Component { id: toggleC; ToggleState {} }
    Component { id: spyC; SignalSpy {} }
    Component {
        id: storeC
        QtObject {
            property string timerState: "idle"
            property int timerMinutes: 25
            property string timerEnd: "0"
            property string timerLeft: "0"
            property string timerStamp: "0"
        }
    }
    Component {
        id: timerC
        TimerData {
            property real at: 1000000000000
            clock: function () { return at }
        }
    }

    function test_a_switch_is_never_on_before_the_system_says_so() {
        var s = createTemporaryObject(toggleC, this, { available: true, timeout: 50 })
        verify(s.request(true))
        verify(s.pending && !s.on && !s.failed)
        verify(!s.request(true), "one request at a time")
        s.actual = true
        verify(s.on && !s.pending && !s.failed)
    }

    function test_a_switch_that_does_not_move_has_failed() {
        var s = createTemporaryObject(toggleC, this, { available: true, timeout: 30 })
        s.request(true)
        tryCompare(s, "failed", true, 1000)
        verify(!s.on && !s.pending)
        // A later change from the system clears the failure.
        s.actual = true
        verify(s.on && !s.failed)
    }

    function test_a_failed_command_shows_at_once_and_an_unavailable_switch_takes_no_request() {
        var s = createTemporaryObject(toggleC, this, { available: true })
        s.request(true)
        s.fail()
        verify(s.failed && !s.on)
        s.available = false
        verify(!s.failed && !s.request(true))
        s.actual = true
        verify(!s.on, "unavailable is never on")
    }

    function make(store) { return createTemporaryObject(timerC, this, { store: store }) }

    function test_countdown_text() {
        compare(TimerMath.text(25 * 60000), "25:00")
        compare(TimerMath.text(1), "0:01")
        compare(TimerMath.text(0), "0:00")
        compare(TimerMath.text(3900000), "1:05:00")
    }

    function test_a_timer_counts_from_the_wall_clock_across_suspend() {
        var store = createTemporaryObject(storeC, this)
        var t = make(store)
        var done = createTemporaryObject(spyC, this, { target: t, signalName: "finished" })
        t.start()
        var end = t.at + 25 * 60000
        t.at += 10 * 60000
        t.tick()
        compare(t.leftMs, 15 * 60000)
        compare(t.stamp, end)
        // Asleep past the end: it reports the time it ended, once.
        t.at += 3 * 3600000
        t.tick()
        t.tick()
        compare(t.phase, "done")
        compare(done.count, 1)
        compare(done.signalArguments[0][0], end)
        compare(done.signalArguments[0][1], 25)
    }

    function test_a_timer_survives_a_restart_of_the_shell() {
        var store = createTemporaryObject(storeC, this)
        var first = make(store)
        first.start()
        var again = make(store)
        again.at = first.at + 5 * 60000
        again.tick()
        compare(again.phase, "run")
        compare(again.leftMs, 20 * 60000)
        var late = make(store)
        late.at = first.at + 40 * 60000
        var done = createTemporaryObject(spyC, this, { target: late, signalName: "finished" })
        late.tick()
        compare(done.count, 1)
        // Restarted again after it was reported: no second notification.
        var after = make(store)
        var none = createTemporaryObject(spyC, this, { target: after, signalName: "finished" })
        after.tick()
        compare(after.phase, "done")
        compare(none.count, 0)
    }

    function test_pause_keeps_the_time_left() {
        var store = createTemporaryObject(storeC, this)
        var t = make(store)
        t.choose(5)
        t.start()
        t.at += 60000
        t.pause()
        compare(t.phase, "pause")
        compare(t.leftMs, 4 * 60000)
        compare(t.stamp, t.at)
        t.at += 3600000
        t.tick()
        compare(t.leftMs, 4 * 60000)
        t.resume()
        t.at += 60000
        t.tick()
        compare(t.leftMs, 3 * 60000)
        t.stop()
        compare(t.phase, "idle")
        compare(t.leftMs, 5 * 60000)
    }

    function test_a_clock_set_back_never_gives_more_than_the_whole_length() {
        var store = createTemporaryObject(storeC, this)
        var t = make(store)
        t.start()
        t.at -= 3600000
        t.tick()
        compare(t.leftMs, 25 * 60000)
    }

    // What a damaged settings file can hold: the timer is idle, or runs for one length, and never looks all the time.
    function test_a_damaged_timer_is_idle() {
        var bad = [{ timerState: "run", timerEnd: "abc" }, { timerState: "run", timerEnd: "1e999" }, { timerState: "run", timerEnd: "" },
                   { timerState: "run", timerEnd: "-5" }, { timerState: "run", timerEnd: "1e300" }, { timerState: "pause", timerLeft: "abc" },
                   { timerState: "pause", timerLeft: "-1" }, { timerState: "done", timerStamp: "x" }, { timerState: "7" }]
        for (var i = 0; i < bad.length; i++) {
            var store = createTemporaryObject(storeC, this, bad[i]), t = make(store), name = JSON.stringify(bad[i])
            compare(t.phase, "idle", name)
            compare(t.leftMs, 25 * 60000, name)
            t.tick()
            t.start()
            compare(t.phase, "run", name)
            compare(t.leftMs, 25 * 60000, name)
        }
        var long = make(createTemporaryObject(storeC, this, { timerState: "pause", timerLeft: "9e12", timerStamp: "1" }))
        compare(long.leftMs, 25 * 60000)
        var far = make(createTemporaryObject(storeC, this, { timerState: "run", timerEnd: "4e15" }))
        far.tick()
        far.at += 25 * 60000
        far.tick()
        compare(far.phase, "done")
        var odd = [NaN, -5, Infinity, undefined]
        for (var k = 0; k < odd.length; k++) {
            compare(TimerMath.wait(odd[k], true), 1000, String(odd[k]))
            compare(TimerMath.wait(odd[k], false), 30000, String(odd[k]))
        }
    }

    function test_covers_on_this_computer_only() {
        compare(MediaMath.localArt("file:///tmp/a.png"), "file:///tmp/a.png")
        compare(MediaMath.localArt("data:image/png;base64,AAAA"), "data:image/png;base64,AAAA")
        var no = ["https://example.org/a.png", "http://x/a", "file://server/a.png", "data:text/html,x", "/tmp/a.png", "qrc:/a.png", "", undefined]
        for (var i = 0; i < no.length; i++)
            compare(MediaMath.localArt(no[i]), "", String(no[i]))
        compare(MediaMath.time(72000000), "1:12")
    }

    function test_captures_linger_then_count_as_recent_then_clear() {
        var c = PrivacyMath.parse('[{"kind":"camera","name":"Zoom","since":100,"source":"program"},{"kind":"location"},'
                                  + '{"kind":"microphone","app_id":"org.example","since":0,"source":"odd"}]')
        compare(c.length, 2)
        compare(c[1].source, "app")
        var r = PrivacyMath.step({}, c, 1000)
        compare(r.rows[0].state, "use")
        // "named by the app" only when a name was given: the microphone's entry has none.
        verify(!r.rows[0].reported && !r.rows[1].reported)
        compare(r.rows[1].names[0], "org.example")
        verify(PrivacyMath.step({}, PrivacyMath.parse('[{"kind":"microphone","name":"Rec","source":"odd"}]'), 1000).rows[1].reported)
        compare(r.rows[2].state, "idle")
        compare(r.wait, 0)
        r = PrivacyMath.step(r.history, [], 2000)
        compare(r.rows[0].state, "use")
        compare(r.wait, 5000)
        r = PrivacyMath.step(r.history, [], 7000)
        compare(r.rows[0].state, "recent")
        compare(r.wait, 15000)
        r = PrivacyMath.step(r.history, [], 22000)
        compare(r.rows[0].state, "idle")
        compare(r.wait, 0)
        compare(PrivacyMath.parse("not json").length, 0)
        compare(PrivacyMath.parse('{"kind":"camera"}').length, 0)
    }
}
