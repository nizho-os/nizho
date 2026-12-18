import QtQuick
import QtTest
import "../../desktop/plasma-dotclock/contents/ui/text.js" as T
import "../../desktop/plasma-dot-worldclock/contents/ui/zones.js" as Zones

TestCase {
    name: "DotClockText"

    function at(h, m) { return new Date(2026, 11, 18, h, m, 0) }

    function test_twelve_hour() {
        compare(T.timeText(at(0, 5), true), "12:05")
        compare(T.timeText(at(9, 30), true), "9:30")
        compare(T.timeText(at(12, 0), true), "12:00")
        compare(T.timeText(at(14, 44), true), "2:44")
        compare(T.timeText(at(23, 59), true), "11:59")
    }

    function test_twenty_four_hour() {
        compare(T.timeText(at(0, 5), false), "00:05")
        compare(T.timeText(at(14, 44), false), "14:44")
    }

    function test_midnight_in_12_hour_mode_shows_twelve() {
        compare(T.timeText(at(0, 0), true), "12:00")
        compare(T.timeText(at(12, 0), true), "12:00")
    }

    function test_city_is_named_like_the_world_clock_names_it() {
        var ids = ["Asia/Kolkata", "America/Argentina/Buenos_Aires", "Etc/GMT+5", "Etc/GMT-9", "UTC", "Local", "Europe/London"]
        for (var i = 0; i < ids.length; i++)
            compare(T.city(ids[i]), Zones.city(ids[i]), ids[i])
        compare(T.city("Asia/Kolkata"), "Kolkata")
    }
}
