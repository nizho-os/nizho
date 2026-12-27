import QtQuick
import QtTest
import "../../desktop/plasma-quicksettings/contents/ui/backend/Speed.js" as S
import "../../desktop/plasma-quicksettings/contents/ui/MenuText.js" as Text

// The speed of a network card: bytes in, one calm line out. Times and bytes are made up.
TestCase {
    name: "MenuSpeed"

    // One reading every 2 s; `down` and `up` are bytes a second. Returns "active down up" after each.
    function run(m, steps, from) {
        var out = [], t = from
        steps.forEach(function (s) {
            t += 2000
            m.a = (m.a || 7e9) + s[0] * 2
            m.b = (m.b || 3e9) + s[1] * 2
            S.feed(m.rx, m.a, t - 100, 2000)
            S.feed(m.tx, m.b, t - 90, 2000)
            S.read(m, t, 2000)
            out.push([m.known, m.active, m.down, m.up])
        })
        return out
    }

    function test_the_first_number_is_no_speed() {
        var m = S.meter(0)
        S.feed(m.rx, 7e9, 100, 2000)                        // all of it went through before anybody counted
        S.read(m, 2000, 2000)
        compare([m.known, m.active, m.down], [false, false, 0])
        S.feed(m.rx, 7e9 + 2400000, 2100, 2000)
        S.read(m, 4000, 2000)
        compare([m.known, m.active, m.down], [true, true, 1200000])
    }
    function test_an_idle_card_is_known_to_be_idle() {
        var m = S.meter(0)
        S.read(m, 2000, 2000)
        compare(m.known, false)
        S.read(m, 6000, 2000)
        compare([m.known, m.active], [true, false])
    }
    function test_a_card_that_says_nothing_is_not_called_quiet() {
        var m = S.meter(0)
        S.feed(m.rx, 0, 100, 2000)                          // what KDE writes before the first number
        S.read(m, 6000, 2000)
        compare([m.known, m.heard, m.active], [true, false, false])
        S.feed(m.rx, 7e9, 6100, 2000)
        S.read(m, 8000, 2000)
        compare([m.heard, m.active], [true, false])
    }
    function test_in_use_starts_at_10_and_ends_below_5() {
        var m = S.meter(0)
        var on = run(m, [[0, 0], [9000, 0], [9900, 300], [10000, 0], [7000, 0], [5000, 0], [9000, 100]], 0).map(function (r) { return r[1] })
        compare(on, [false, false, false, true, true, true, true])
        compare(run(m, [[0, 12000], [0, 12000]], 14000)[1], [true, true, 0, 12000])         // sending counts too
    }
    function test_no_flicker_when_the_traffic_comes_in_bursts() {
        var m = S.meter(0)
        var r = run(m, [[0, 0], [50000, 0], [200, 0], [50000, 0], [0, 0], [40000, 0], [100, 0], [100, 0], [100, 0]], 0)
        compare(r.map(function (x) { return x[1] }), [false, true, true, true, true, true, true, false, false])
        compare(r[2][2], 50000)                             // one quiet reading does not write "0 KB/s"
        compare(r[7][2], 100)
    }
    function test_it_stops_when_no_news_comes() {
        var m = S.meter(0)
        run(m, [[0, 0], [50000, 0]], 0)
        var on = []
        for (var t = 6000; t <= 14000; t += 2000) { S.read(m, t, 2000); on.push(m.active) }
        compare(on, [true, true, false, false, false])      // no news yet, the first quiet reading, over
    }
    function test_a_counter_that_starts_again_is_no_speed() {
        var m = S.meter(0)
        run(m, [[0, 0], [50000, 0]], 0)
        S.feed(m.rx, 400, 5900, 2000)
        compare(m.rx.rate, 0)
    }
    function test_words() {
        compare([0, 499, 80000, 999499, 999500, 1200000, 9949999, 9950000, 112300000].map(Text.rate),
                ["0 KB/s", "0 KB/s", "80 KB/s", "999 KB/s", "1.0 MB/s", "1.2 MB/s", "9.9 MB/s", "10 MB/s", "112 MB/s"])
    }
    function test_only_the_last_one_switches_off() {
        S.hold("/made/up"); S.hold("/made/up")
        compare(S.release("/made/up"), false)
        compare(S.release("/made/up"), true)
    }
}
