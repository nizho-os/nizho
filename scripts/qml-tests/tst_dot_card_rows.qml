import QtQuick
import QtTest
import "../../desktop/plasma-dot-common"

TestCase {
    name: "DotCardRows"

    function test_full_size_number_keeps_the_clock_rows() {
        var r = Dot.cardRows(84, 1)
        compare(r.numY, 58)
        compare(r.footY, 158)
    }
    function test_a_fitted_100_is_centred_and_the_foot_stays() {
        var r = Dot.cardRows(56, 1)
        compare(r.numY, 68)
        compare(r.footY, 150)
    }
    function test_the_threshold_is_76() {
        compare(Dot.cardRows(76, 1).numY, 58)
        compare(Dot.cardRows(76, 1).footY, 150)
        compare(Dot.cardRows(75, 1).numY, 59)
        compare(Dot.cardRows(75, 1).footY, 150)
    }
    function test_rows_are_whole_device_pixels() {
        var dprs = [1, 1.25, 1.5, 2]
        for (var i = 0; i < dprs.length; i++)
            for (var h = 40; h <= 84; h += 4) {
                var r = Dot.cardRows(h, dprs[i])
                fuzzyCompare(r.numY * dprs[i], Math.round(r.numY * dprs[i]), 0.0001)
                fuzzyCompare(r.footY * dprs[i], Math.round(r.footY * dprs[i]), 0.0001)
            }
    }
}
