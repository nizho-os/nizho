import QtQuick
import QtTest
import "../../desktop/plasma-dot-worldclock/contents/ui/zones.js" as Z

TestCase {
    name: "DotZones"

    // Stand-in for Plasma's i18n: fill %1, %2 in order.
    function i18n(s) {
        var args = Array.prototype.slice.call(arguments, 1)
        return s.replace(/%(\d)/g, function (m, n) { return args[n - 1] })
    }
    function rel(zone, local, days) { return Z.relation(zone, local, days, i18n) }

    readonly property int h: 3600
    readonly property int ist: 5 * 3600 + 1800

    function test_city_names() {
        compare(Z.city("Asia/Kolkata"), "Kolkata")
        compare(Z.city("America/Argentina/Buenos_Aires"), "Buenos Aires")
        compare(Z.city("America/Port-au-Prince"), "Port-au-Prince")
        compare(Z.city("America/St_Johns"), "St Johns")
        compare(Z.city("Etc/GMT+5"), "GMT\u22125")
        compare(Z.city("Etc/GMT-9"), "GMT+9")
        compare(Z.city("Etc/GMT+12"), "GMT\u221212")
        compare(Z.city("Etc/GMT-14"), "GMT+14")
        compare(Z.city("UTC"), "UTC")
    }
    function test_filter() {
        var ids = ["Asia/Kolkata", "Asia/Tokyo", "America/Argentina/Buenos_Aires", "America/St_Johns", "Europe/London", "Etc/GMT+5"]
        compare(Z.filter(ids, "").length, 6)
        compare(Z.filter(ids, "tok").join(), "Asia/Tokyo")
        compare(Z.filter(ids, "TOKYO").join(), "Asia/Tokyo")
        compare(Z.filter(ids, "buenos aires").join(), "America/Argentina/Buenos_Aires")
        compare(Z.filter(ids, "buenos_aires").join(), "America/Argentina/Buenos_Aires")
        compare(Z.filter(ids, "st johns").join(), "America/St_Johns")
        compare(Z.filter(ids, "st_johns").join(), "America/St_Johns")
        // The full id counts too: "argentina" is not a city part.
        compare(Z.filter(ids, "argentina").join(), "America/Argentina/Buenos_Aires")
        compare(Z.filter(ids, "asia").length, 2)
        compare(Z.filter(ids, "  london ").join(), "Europe/London")
        compare(Z.filter(ids, "nowhere").length, 0)
    }
    function test_offset_text() {
        compare(Z.offsetSeconds("UTC+05:30"), 19800)
        compare(Z.offsetSeconds("UTC-03:30"), -12600)
        compare(Z.offsetSeconds("UTC\u221203:30"), -12600)
        compare(Z.offsetSeconds("UTC+00:00"), 0)
        verify(isNaN(Z.offsetSeconds("")))
        verify(isNaN(Z.offsetSeconds("+0530")))
    }
    function test_gmt_label() {
        compare(Z.gmtLabel(9 * h), "GMT+9")
        compare(Z.gmtLabel(ist), "GMT+5:30")
        compare(Z.gmtLabel(-(3 * h + 1800)), "GMT\u22123:30")
        compare(Z.gmtLabel(0), "GMT")
        compare(Z.gmtLabel(5 * h + 2700), "GMT+5:45")
        compare(Z.gmtLabel(-5 * h), "GMT\u22125")
    }
    function test_relation_ahead() {
        compare(rel(9 * h, ist, 0), "GMT+9 \u00b7 3 h 30 min ahead")
        compare(rel(5 * h + 2700, ist, 0), "GMT+5:45 \u00b7 15 min ahead")
        compare(rel(8 * h, ist, 0), "GMT+8 \u00b7 2 h 30 min ahead")
    }
    function test_relation_behind_and_one_minus_sign() {
        var t = rel(-(3 * h + 1800), ist, 0)
        compare(t, "GMT\u22123:30 \u00b7 9 h behind")
        // One minus sign style: the real minus, never a hyphen-minus, in the label.
        verify(t.indexOf("-") < 0)
        compare(rel(0, ist, 0), "GMT \u00b7 5 h 30 min behind")
        compare(rel(-5 * h, 0, 0), "GMT\u22125 \u00b7 5 h behind")
    }
    function test_relation_same_zone() {
        compare(rel(ist, ist, 0), "GMT+5:30 \u00b7 same time")
    }
    function test_relation_crossing_midnight() {
        compare(rel(9 * h, ist, 1), "GMT+9 \u00b7 3 h 30 min ahead, tomorrow")
        compare(rel(-(3 * h + 1800), ist, -1), "GMT\u22123:30 \u00b7 9 h behind, yesterday")
    }
    function test_day_difference() {
        compare(Z.dayDifference(new Date(2026, 11, 18, 3, 11), new Date(2026, 11, 17, 23, 41)), 1)
        compare(Z.dayDifference(new Date(2026, 11, 17, 14, 41), new Date(2026, 11, 17, 23, 41)), 0)
        compare(Z.dayDifference(new Date(2026, 11, 16, 23, 0), new Date(2026, 11, 17, 8, 0)), -1)
        // Month and year borders.
        compare(Z.dayDifference(new Date(2027, 0, 1, 0, 30), new Date(2026, 11, 31, 22, 0)), 1)
    }
    function test_wall_seconds_ignores_the_zone_of_the_date() {
        var a = new Date(2026, 11, 17, 3, 11, 5)
        compare(Z.wallSeconds(a) - Z.wallSeconds(new Date(2026, 11, 17, 3, 11, 4)), 1)
    }
}
