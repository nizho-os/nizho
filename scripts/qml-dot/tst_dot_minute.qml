import QtQuick
import QtTest
import "../../desktop/plasma-dot-common"

TestCase {
    name: "DotMinute"
    when: windowShown
    visible: true
    width: 100
    height: 100

    // A clock that follows real time from a chosen start.
    QtObject {
        id: fake
        property real base: 0
        property real started: 0
        function start(ms) { base = ms; started = Date.now() }
        function now() { return new Date(base + (Date.now() - started)) }
    }
    SignalSpy { id: spy; signalName: "minutesChanged" }

    function local(h, m, s, ms) { return new Date(2026, 11, 19, h, m, s, ms).getTime() }

    Component { id: c; DotMinute { source: fake.now } }

    function test_interval_is_the_time_left_in_the_minute() {
        var m = createTemporaryObject(c, this)
        compare(m.untilNext(0), 60005)
        compare(m.untilNext(59999), 6)
        compare(m.untilNext(30250), 29755)
        compare(m.untilNext(60000), 60005)
    }

    function test_reads_the_clock_on_start() {
        fake.start(local(10, 31, 20, 0))
        var m = createTemporaryObject(c, this)
        compare(m.hours, 10)
        compare(m.minutes, 31)
        verify(Math.abs(m.instant - local(10, 31, 20, 0)) < 1000, "instant is the instant that was read")
    }

    function test_fires_on_the_minute_boundary_and_not_before() {
        fake.start(local(10, 31, 59, 850))
        var t0 = Date.now()
        var m = createTemporaryObject(c, this)
        compare(m.minutes, 31)
        spy.target = m
        spy.clear()
        wait(60)
        compare(m.minutes, 31, "not before the boundary")
        spy.wait(1000)
        compare(m.minutes, 32)
        compare(m.hours, 10)
        verify(Date.now() - t0 >= 148, "fired no earlier than the boundary")
    }

    function test_rolls_the_hour_and_aims_at_the_next_minute() {
        fake.start(local(10, 59, 59, 900))
        var m = createTemporaryObject(c, this)
        tryCompare(m, "hours", 11, 1500)
        compare(m.minutes, 0)
    }
}
