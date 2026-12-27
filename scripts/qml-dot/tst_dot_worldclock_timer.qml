import QtQuick
import QtTest
import "../../desktop/plasma-dot-worldclock/contents/ui/zones.js" as Z
import "../../desktop/plasma-dot-common"

// The world clock reads one DotMinute (a single-shot timer aimed at the next minute boundary) and derives both
// cities from its instant: nothing changes before the boundary, both change on it, and nothing ticks every second.
TestCase {
    name: "DotWorldClockTimer"
    when: windowShown
    visible: true
    width: 100
    height: 100

    QtObject {
        id: fake
        property real base: 0
        property real started: 0
        function start(ms) { base = ms; started = Date.now() }
        function now() { return new Date(base + (Date.now() - started)) }
    }
    Component { id: c; DotMinute { source: fake.now } }
    SignalSpy { id: spy; signalName: "instantChanged" }

    function shown(m, offset) { return Z.timeText(Z.wallAt(m.instant, offset), false) }

    function test_both_cities_change_together_on_the_minute_and_not_before() {
        // 23:58:59.850 UTC on Sat 27 March 2027: London (GMT, offset 0) 23:58, Tokyo (+9) 08:58 on the 28th.
        fake.start(Date.UTC(2027, 2, 27, 23, 58, 59, 850))
        var m = createTemporaryObject(c, this)
        compare(shown(m, 0), "23:58")
        compare(shown(m, 9 * 3600), "08:58")
        spy.target = m
        spy.clear()
        wait(60)
        compare(shown(m, 0), "23:58", "London unchanged before the boundary")
        spy.wait(1000)
        compare(shown(m, 0), "23:59")
        compare(shown(m, 9 * 3600), "08:59")
        compare(spy.count, 1, "one read for the minute")
    }

    function test_midnight_in_a_city_moves_its_day() {
        fake.start(Date.UTC(2027, 2, 27, 23, 59, 59, 850))
        var m = createTemporaryObject(c, this)
        var before = Z.wallAt(m.instant, 0)
        spy.target = m
        spy.clear()
        spy.wait(1000)
        var after = Z.wallAt(m.instant, 0)
        compare(Z.dayShift(after, before), 1)
        compare(Z.timeText(after, false), "00:00")
    }

    function test_no_per_second_reads() {
        fake.start(Date.UTC(2027, 2, 28, 10, 0, 10, 0))
        var m = createTemporaryObject(c, this)
        spy.target = m
        spy.clear()
        wait(1600)
        compare(spy.count, 0, "no read in 1.6 s in the middle of a minute")
    }
}
