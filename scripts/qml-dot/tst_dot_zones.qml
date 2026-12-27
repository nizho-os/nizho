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
    // Europe/London in March 2027: BST begins at 01:00 UTC on Sunday 28 March (offset 0 -> 3600). The offsets are
    // what Plasma's Clock reports for the zone ("UTC+00:00", then "UTC+01:00"); this tests our maths on them, not tzdata.
    readonly property int kolkata: 19800
    function utc(y, mo, d, h, mi) { return Date.UTC(y, mo, d, h, mi) }
    function wall(ms, offsetText) { return Z.wallAt(ms, Z.offsetSeconds(offsetText)) }
    function clock(ms, offsetText, twelve) { return Z.timeText(wall(ms, offsetText), twelve) }

    function test_london_the_minute_before_and_after_the_clocks_go_forward() {
        compare(clock(utc(2027, 2, 28, 0, 59), "UTC+00:00", false), "00:59")
        compare(clock(utc(2027, 2, 28, 1, 0), "UTC+01:00", false), "02:00")
        compare(clock(utc(2027, 2, 28, 1, 0), "UTC+01:00", true), "2:00")
        compare(clock(utc(2027, 2, 28, 0, 59), "UTC+00:00", true), "12:59")
        compare(Z.meridiem(wall(utc(2027, 2, 28, 0, 59), "UTC+00:00")), "AM")
        compare(Z.meridiem(wall(utc(2027, 2, 28, 12, 0), "UTC+01:00")), "PM")
    }
    function test_london_against_kolkata_across_the_boundary() {
        // 5 h 30 min ahead of London before the change, 4 h 30 min after it: the minute after 00:59 UTC.
        var before = wall(utc(2027, 2, 28, 0, 59), "UTC+00:00"), after = wall(utc(2027, 2, 28, 1, 0), "UTC+01:00")
        var kb = Z.wallAt(utc(2027, 2, 28, 0, 59), kolkata), ka = Z.wallAt(utc(2027, 2, 28, 1, 0), kolkata)
        compare(Z.timeText(kb, false), "06:29")
        compare(Z.timeText(ka, false), "06:30")
        // The same date in both: no offset text.
        compare(Z.dayShift(before, kb), 0)
        compare(Z.dayShift(after, ka), 0)
    }
    function test_day_offset_is_minus_one_while_london_is_still_on_the_day_before() {
        // 23:30 UTC on Saturday 27 March is 05:00 on the 28th in Kolkata, and 23:30 (still GMT) in London.
        var ms = utc(2027, 2, 27, 23, 30)
        var london = wall(ms, "UTC+00:00"), here = Z.wallAt(ms, kolkata)
        compare(Z.dayShift(london, here), -1)
        compare(Z.dayText(Z.dayShift(london, here)), "\u22121")
        compare(Z.dayText(Z.dayShift(here, london)), "+1")
    }
    function test_day_offset_plus_one_for_tokyo_late_in_the_evening_here() {
        var ms = utc(2027, 2, 27, 20, 0)   // 16:00 on the 27th in New York (EDT, UTC-4), 05:00 on the 28th in Tokyo
        var ny = Z.wallAt(ms, -4 * 3600), tokyo = Z.wallAt(ms, 9 * 3600)
        compare(Z.dayShift(tokyo, ny), 1)
        compare(Z.dayText(1), "+1")
    }
    function test_day_offset_across_a_month_and_a_year_border() {
        var ms = utc(2026, 11, 31, 20, 0)
        compare(Z.dayShift(Z.wallAt(ms, 5 * 3600 + 1800), Z.wallAt(ms, 0)), 1)   // 01:30 on 1 Jan vs 20:00 on 31 Dec
        compare(Z.dayShift(Z.wallAt(utc(2027, 2, 1, 0, 30), 0), Z.wallAt(utc(2027, 2, 1, 0, 30), -3600)), 1)
        compare(Z.dayShift(Z.wallAt(utc(2028, 1, 29, 0, 10), 0), Z.wallAt(utc(2028, 1, 29, 0, 10), -3600)), 1)   // leap day
    }
    function test_day_offset_is_zero_when_the_dates_match_and_empty_text() {
        var ms = utc(2027, 2, 28, 10, 0)
        compare(Z.dayShift(Z.wallAt(ms, 0), Z.wallAt(ms, kolkata)), 0)
        compare(Z.dayText(0), "")
        compare(Z.dayText(-2), "\u22122")
        verify(Z.dayText(-1).indexOf("-") < 0)
    }
    function test_clocks_go_back_in_october_the_repeated_hour_reads_the_same_but_is_not_one_instant() {
        compare(clock(utc(2027, 9, 31, 0, 30), "UTC+01:00", false), "01:30")
        compare(clock(utc(2027, 9, 31, 1, 30), "UTC+00:00", false), "01:30")
    }
    function test_the_result_does_not_depend_on_this_machines_zone() {
        // wallAt reads UTC fields only: the fields are the same whatever TZ the test runs in.
        var w = Z.wallAt(utc(2027, 2, 28, 1, 0), 3600)
        compare(w.hours, 2)
        compare(w.minutes, 0)
        compare(w.day, 28)
        compare(w.month, 2)
    }
    // Expected walls come from the IANA database (Python zoneinfo, generated once): each row is a zone, an instant in
    // ms, the offset text Plasma's Clock gives at that instant (DST included), and the zone's year, month (0-based),
    // day, hour and minute. A wrong offset parse or wall calculation fails here. A tile that shows TOKYO 21:04 beside
    // UTC 15:30 is the layout test's fixed text, not a reading: Tokyo is UTC+9.
    function test_walls_match_the_tz_database_across_dst_and_odd_offsets() {
        var rows = [
            ["America/New_York", 1772884800000, "UTC-05:00", 2026, 2, 7, 7, 0],
            ["America/New_York", 1772971200000, "UTC-04:00", 2026, 2, 8, 8, 0],
            ["America/New_York", 1773057600000, "UTC-04:00", 2026, 2, 9, 8, 0],
            ["America/New_York", 1774699200000, "UTC-04:00", 2026, 2, 28, 8, 0],
            ["America/New_York", 1774785600000, "UTC-04:00", 2026, 2, 29, 8, 0],
            ["America/New_York", 1774872000000, "UTC-04:00", 2026, 2, 30, 8, 0],
            ["America/New_York", 1792929600000, "UTC-04:00", 2026, 9, 25, 8, 0],
            ["America/New_York", 1793534400000, "UTC-05:00", 2026, 10, 1, 7, 0],
            ["America/New_York", 1793620800000, "UTC-05:00", 2026, 10, 2, 7, 0],
            ["America/New_York", 1775304000000, "UTC-04:00", 2026, 3, 4, 8, 0],
            ["America/New_York", 1775390400000, "UTC-04:00", 2026, 3, 5, 8, 0],
            ["Europe/London", 1772884800000, "UTC+00:00", 2026, 2, 7, 12, 0],
            ["Europe/London", 1772971200000, "UTC+00:00", 2026, 2, 8, 12, 0],
            ["Europe/London", 1773057600000, "UTC+00:00", 2026, 2, 9, 12, 0],
            ["Europe/London", 1774699200000, "UTC+00:00", 2026, 2, 28, 12, 0],
            ["Europe/London", 1774785600000, "UTC+01:00", 2026, 2, 29, 13, 0],
            ["Europe/London", 1774872000000, "UTC+01:00", 2026, 2, 30, 13, 0],
            ["Europe/London", 1792929600000, "UTC+00:00", 2026, 9, 25, 12, 0],
            ["Europe/London", 1793534400000, "UTC+00:00", 2026, 10, 1, 12, 0],
            ["Europe/London", 1793620800000, "UTC+00:00", 2026, 10, 2, 12, 0],
            ["Europe/London", 1775304000000, "UTC+01:00", 2026, 3, 4, 13, 0],
            ["Europe/London", 1775390400000, "UTC+01:00", 2026, 3, 5, 13, 0],
            ["Asia/Kolkata", 1772884800000, "UTC+05:30", 2026, 2, 7, 17, 30],
            ["Asia/Kolkata", 1772971200000, "UTC+05:30", 2026, 2, 8, 17, 30],
            ["Asia/Kolkata", 1773057600000, "UTC+05:30", 2026, 2, 9, 17, 30],
            ["Asia/Kolkata", 1774699200000, "UTC+05:30", 2026, 2, 28, 17, 30],
            ["Asia/Kolkata", 1774785600000, "UTC+05:30", 2026, 2, 29, 17, 30],
            ["Asia/Kolkata", 1774872000000, "UTC+05:30", 2026, 2, 30, 17, 30],
            ["Asia/Kolkata", 1792929600000, "UTC+05:30", 2026, 9, 25, 17, 30],
            ["Asia/Kolkata", 1793534400000, "UTC+05:30", 2026, 10, 1, 17, 30],
            ["Asia/Kolkata", 1793620800000, "UTC+05:30", 2026, 10, 2, 17, 30],
            ["Asia/Kolkata", 1775304000000, "UTC+05:30", 2026, 3, 4, 17, 30],
            ["Asia/Kolkata", 1775390400000, "UTC+05:30", 2026, 3, 5, 17, 30],
            ["Asia/Kathmandu", 1772884800000, "UTC+05:45", 2026, 2, 7, 17, 45],
            ["Asia/Kathmandu", 1772971200000, "UTC+05:45", 2026, 2, 8, 17, 45],
            ["Asia/Kathmandu", 1773057600000, "UTC+05:45", 2026, 2, 9, 17, 45],
            ["Asia/Kathmandu", 1774699200000, "UTC+05:45", 2026, 2, 28, 17, 45],
            ["Asia/Kathmandu", 1774785600000, "UTC+05:45", 2026, 2, 29, 17, 45],
            ["Asia/Kathmandu", 1774872000000, "UTC+05:45", 2026, 2, 30, 17, 45],
            ["Asia/Kathmandu", 1792929600000, "UTC+05:45", 2026, 9, 25, 17, 45],
            ["Asia/Kathmandu", 1793534400000, "UTC+05:45", 2026, 10, 1, 17, 45],
            ["Asia/Kathmandu", 1793620800000, "UTC+05:45", 2026, 10, 2, 17, 45],
            ["Asia/Kathmandu", 1775304000000, "UTC+05:45", 2026, 3, 4, 17, 45],
            ["Asia/Kathmandu", 1775390400000, "UTC+05:45", 2026, 3, 5, 17, 45],
            ["Pacific/Chatham", 1772884800000, "UTC+13:45", 2026, 2, 8, 1, 45],
            ["Pacific/Chatham", 1772971200000, "UTC+13:45", 2026, 2, 9, 1, 45],
            ["Pacific/Chatham", 1773057600000, "UTC+13:45", 2026, 2, 10, 1, 45],
            ["Pacific/Chatham", 1774699200000, "UTC+13:45", 2026, 2, 29, 1, 45],
            ["Pacific/Chatham", 1774785600000, "UTC+13:45", 2026, 2, 30, 1, 45],
            ["Pacific/Chatham", 1774872000000, "UTC+13:45", 2026, 2, 31, 1, 45],
            ["Pacific/Chatham", 1792929600000, "UTC+13:45", 2026, 9, 26, 1, 45],
            ["Pacific/Chatham", 1793534400000, "UTC+13:45", 2026, 10, 2, 1, 45],
            ["Pacific/Chatham", 1793620800000, "UTC+13:45", 2026, 10, 3, 1, 45],
            ["Pacific/Chatham", 1775304000000, "UTC+13:45", 2026, 3, 5, 1, 45],
            ["Pacific/Chatham", 1775390400000, "UTC+12:45", 2026, 3, 6, 0, 45],
            ["Asia/Tokyo", 1772884800000, "UTC+09:00", 2026, 2, 7, 21, 0],
            ["Asia/Tokyo", 1772971200000, "UTC+09:00", 2026, 2, 8, 21, 0],
            ["Asia/Tokyo", 1773057600000, "UTC+09:00", 2026, 2, 9, 21, 0],
            ["Asia/Tokyo", 1774699200000, "UTC+09:00", 2026, 2, 28, 21, 0],
            ["Asia/Tokyo", 1774785600000, "UTC+09:00", 2026, 2, 29, 21, 0],
            ["Asia/Tokyo", 1774872000000, "UTC+09:00", 2026, 2, 30, 21, 0],
            ["Asia/Tokyo", 1792929600000, "UTC+09:00", 2026, 9, 25, 21, 0],
            ["Asia/Tokyo", 1793534400000, "UTC+09:00", 2026, 10, 1, 21, 0],
            ["Asia/Tokyo", 1793620800000, "UTC+09:00", 2026, 10, 2, 21, 0],
            ["Asia/Tokyo", 1775304000000, "UTC+09:00", 2026, 3, 4, 21, 0],
            ["Asia/Tokyo", 1775390400000, "UTC+09:00", 2026, 3, 5, 21, 0],
            ["UTC", 1772884800000, "UTC+00:00", 2026, 2, 7, 12, 0],
            ["UTC", 1772971200000, "UTC+00:00", 2026, 2, 8, 12, 0],
            ["UTC", 1773057600000, "UTC+00:00", 2026, 2, 9, 12, 0],
            ["UTC", 1774699200000, "UTC+00:00", 2026, 2, 28, 12, 0],
            ["UTC", 1774785600000, "UTC+00:00", 2026, 2, 29, 12, 0],
            ["UTC", 1774872000000, "UTC+00:00", 2026, 2, 30, 12, 0],
            ["UTC", 1792929600000, "UTC+00:00", 2026, 9, 25, 12, 0],
            ["UTC", 1793534400000, "UTC+00:00", 2026, 10, 1, 12, 0],
            ["UTC", 1793620800000, "UTC+00:00", 2026, 10, 2, 12, 0],
            ["UTC", 1775304000000, "UTC+00:00", 2026, 3, 4, 12, 0],
            ["UTC", 1775390400000, "UTC+00:00", 2026, 3, 5, 12, 0],
        ]
        for (var i = 0; i < rows.length; i++) {
            var r = rows[i]
            var off = Z.offsetSeconds(r[2])
            verify(!isNaN(off), r[0] + " offset text " + r[2])
            var w = Z.wallAt(r[1], off)
            var tag = r[0] + " @" + r[1]
            compare(w.year, r[3], tag + " year")
            compare(w.month, r[4], tag + " month")
            compare(w.day, r[5], tag + " day")
            compare(w.hours, r[6], tag + " hour")
            compare(w.minutes, r[7], tag + " minute")
        }
    }
    function test_tokyo_is_nine_hours_ahead_of_utc() {
        var t = utc(2027, 5, 10, 15, 30)
        compare(Z.timeText(Z.wallAt(t, Z.offsetSeconds("UTC+00:00")), false), "15:30")
        compare(Z.timeText(Z.wallAt(t, Z.offsetSeconds("UTC+09:00")), false), "00:30")
        compare(Z.dayShift(Z.wallAt(t, 32400), Z.wallAt(t, 0)), 1)
    }
    function test_twelve_hour_noon_and_midnight() {
        compare(Z.timeText({ hours: 0, minutes: 5 }, true), "12:05")
        compare(Z.timeText({ hours: 12, minutes: 0 }, true), "12:00")
        compare(Z.timeText({ hours: 13, minutes: 7 }, true), "1:07")
        compare(Z.timeText({ hours: 9, minutes: 4 }, false), "09:04")
    }
    function test_day_labels() {
        compare(Z.dayLabel(0, i18n), "SAME DAY")
        compare(Z.dayLabel(1, i18n), "+1 DAY")
        compare(Z.dayLabel(-1, i18n), "\u22121 DAY")
        compare(Z.dayLabel(2, i18n), "+2 DAYS")
        compare(Z.dayLabel(-2, i18n), "\u22122 DAYS")
    }
    function test_spoken_names() {
        compare(Z.spoken("Tokyo", "21:04", 1, i18n), "Tokyo, 21:04, tomorrow")
        compare(Z.spoken("London", "23:30", -1, i18n), "London, 23:30, yesterday")
        compare(Z.spoken("UTC", "15:00", 0, i18n), "UTC, 15:00")
        compare(Z.spoken("Auckland", "9:00 AM", 2, i18n), "Auckland, 9:00 AM, 2 days ahead")
        compare(Z.spoken("Honolulu", "9:00 AM", -2, i18n), "Honolulu, 9:00 AM, 2 days behind")
    }
    function test_wall_seconds_ignores_the_zone_of_the_date() {
        var a = new Date(2026, 11, 17, 3, 11, 5)
        compare(Z.wallSeconds(a) - Z.wallSeconds(new Date(2026, 11, 17, 3, 11, 4)), 1)
    }
}
