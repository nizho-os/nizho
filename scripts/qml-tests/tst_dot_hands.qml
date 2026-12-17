import QtQuick
import QtTest
import "../../desktop/plasma-dot-analogclock/contents/ui/hands.js" as H

TestCase {
    name: "DotHands"

    function test_midnight() {
        var a = H.angles(0, 0, 0)
        compare(a.hour, 0)
        compare(a.minute, 0)
        compare(a.second, 0)
    }
    function test_three_oclock() {
        var a = H.angles(3, 0, 0)
        compare(a.hour, 90)
        compare(a.minute, 0)
        compare(a.second, 0)
    }
    function test_half_past_nine_puts_the_hour_hand_between_nine_and_ten() {
        var a = H.angles(9, 30, 0)
        compare(a.hour, 285)
        compare(a.minute, 180)
        compare(a.second, 0)
    }
    function test_just_before_one() {
        var a = H.angles(12, 59, 59)
        fuzzyCompare(a.hour, 29.5, 0.0001)
        fuzzyCompare(a.minute, (59 + 59 / 60) * 6, 0.0001)
        compare(a.second, 354)
    }
    function test_afternoon_wraps_to_twelve_hours() {
        compare(H.angles(15, 0, 0).hour, 90)
        compare(H.angles(12, 0, 0).hour, 0)
    }
}
