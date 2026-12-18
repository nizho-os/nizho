import QtQuick
import QtTest
import "../../desktop/plasma-dotclock/contents/ui/text.js" as T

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
}
