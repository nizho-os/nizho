import QtQuick
import QtTest
import "../../desktop/plasma-dot-battery/contents/ui/text.js" as T

TestCase {
    name: "DotBatteryText"

    // Stand-ins for Plasma's i18n and i18np: fill %1, %2 in order.
    function i18n(s) {
        var args = Array.prototype.slice.call(arguments, 1)
        return s.replace(/%(\d)/g, function (m, n) { return args[n - 1] })
    }
    function i18np(one, many, n) { return i18n(n === 1 ? one : many, n) }

    function st(hasInternal, state, pluggedIn, ms, percent, threshold) {
        return T.status(hasInternal, state, pluggedIn, ms, percent, threshold, i18n)
    }
    function ac(hasInternal, state, pluggedIn, ms, percent, threshold) {
        return T.accessible(hasInternal, state, pluggedIn, ms, percent, threshold, i18n, i18np)
    }
    readonly property int min: 60000

    function test_no_battery() {
        compare(st(false, "idle", true, 0, 0, 100), "No battery")
        compare(st(false, "discharging", false, 5 * min, 0, 100), "No battery")
        compare(ac(false, "idle", true, 0, 0, 100), "No battery")
    }
    function test_discharging_with_time() {
        compare(st(true, "discharging", false, (3 * 60 + 40) * min, 78, 100), "about 3 h 40 min left")
        compare(st(true, "discharging", false, 25 * min, 20, 100), "about 25 min left")
        compare(st(true, "discharging", false, 59 * min, 20, 100), "about 59 min left")
        compare(st(true, "discharging", false, 60 * min, 20, 100), "about 1 h left")
        compare(st(true, "discharging", false, 61 * min, 20, 100), "about 1 h 1 min left")
    }
    function test_minutes_round_down() {
        compare(st(true, "discharging", false, 25 * min + 59999, 20, 100), "about 25 min left")
        compare(st(true, "discharging", false, 30000, 20, 100), "less than a minute left")
    }
    function test_discharging_without_time() {
        compare(st(true, "discharging", false, 0, 50, 100), "Working out time left")
    }
    function test_charging_full_and_plugged_states() {
        compare(st(true, "charging", true, 40 * min, 50, 100), "Charging")
        compare(st(true, "charging", true, 0, 50, 100), "Charging")
        compare(st(true, "full", true, 0, 100, 100), "Plugged in, full")
    }
    function test_threshold() {
        compare(st(true, "idle", true, 0, 80, 80), "Plugged in, kept at 80%")
        compare(st(true, "idle", true, 0, 79, 80), "Plugged in, kept at 80%")
        compare(st(true, "idle", true, 0, 78, 80), "Plugged in, not charging")
        compare(st(true, "idle", true, 0, 100, 100), "Plugged in, not charging")
        compare(st(true, "idle", true, 0, 60, 0), "Plugged in, not charging")
        compare(st(true, "idle", false, 0, 60, 80), "Not charging")
    }
    function test_accessible() {
        compare(ac(true, "discharging", false, (3 * 60 + 40) * min, 78, 100),
                "Battery 78 percent, about 3 hours and 40 minutes left")
        compare(ac(true, "discharging", false, 60 * min, 78, 100), "Battery 78 percent, about 1 hour left")
        compare(ac(true, "discharging", false, 1 * min, 78, 100), "Battery 78 percent, about 1 minute left")
        compare(ac(true, "discharging", false, 0, 78, 100), "Battery 78 percent, Working out time left")
        compare(ac(true, "charging", true, 0, 50, 100), "Battery 50 percent, Charging")
        compare(ac(true, "idle", true, 0, 80, 80), "Battery 80 percent, Plugged in, kept at 80%")
    }
}
