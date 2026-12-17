import QtQuick
import QtTest
import "../../desktop/plasma-dot-powermode/contents/ui/text.js" as T

TestCase {
    name: "DotPowerModeText"

    function i18n(s) {
        var args = Array.prototype.slice.call(arguments, 1)
        return s.replace(/%(\d)/g, function (m, n) { return args[n - 1] })
    }
    readonly property var all: ["power-saver", "balanced", "performance"]

    function test_labels() {
        compare(T.label("power-saver", i18n), "POWER SAVER")
        compare(T.label("balanced", i18n), "BALANCED")
        compare(T.label("performance", i18n), "PERFORMANCE")
        compare(T.label("some-new-mode", i18n), "SOME NEW MODE")
        compare(T.name("power-saver", i18n), "Power saver")
    }
    function test_next_wraps_in_profile_order() {
        compare(T.next(all, "power-saver", false), "balanced")
        compare(T.next(all, "balanced", false), "performance")
        compare(T.next(all, "performance", false), "power-saver")
        compare(T.next(["performance", "balanced", "power-saver"], "power-saver", false), "performance")
    }
    function test_next_skips_unavailable_performance() {
        compare(T.next(all, "balanced", true), "power-saver")
        compare(T.next(all, "power-saver", true), "balanced")
    }
    function test_next_with_nowhere_to_go() {
        compare(T.next(["balanced"], "balanced", false), "")
        compare(T.next([], "balanced", false), "")
        compare(T.next(["performance"], "performance", true), "")
        compare(T.next(all, "unknown", false), "power-saver")
    }
    function test_notice_priority() {
        var hold = [{ Name: "Steam", Profile: "performance", Reason: "game", Icon: "steam" }]
        compare(T.notice(true, all, false, [], "balanced", "", "", i18n), "")
        compare(T.notice(false, all, false, [], "balanced", "", "", i18n), "Power modes not available here")
        compare(T.notice(true, [], false, [], "balanced", "", "", i18n), "Power modes not available here")
        compare(T.notice(true, all, true, hold, "performance", "lap-detected", "", i18n), "Couldn't change the power mode")
        compare(T.notice(true, all, false, hold, "performance", "", "", i18n), "Held by Steam")
        compare(T.notice(true, all, false, hold, "balanced", "", "", i18n), "")
        compare(T.notice(true, all, false, [], "balanced", "lap-detected", "", i18n), "Performance not available")
    }
    function test_degradation() {
        compare(T.notice(true, all, false, [], "performance", "", "lap-detected", i18n), "Performance limited: laptop on your lap")
        compare(T.notice(true, all, false, [], "performance", "", "high-operating-temperature", i18n), "Performance limited: running hot")
        compare(T.notice(true, all, false, [], "performance", "", "other", i18n), "Performance limited")
        compare(T.notice(true, all, false, [], "balanced", "", "lap-detected", i18n), "")
    }
    function test_holds_shapes() {
        compare(T.activeHolds(undefined, "balanced").length, 0)
        compare(T.activeHolds([], "balanced").length, 0)
        compare(T.activeHolds({ Name: "A", Profile: "balanced" }, "balanced").length, 1)
        compare(T.notice(true, all, false, [{ Profile: "balanced" }], "balanced", "", "", i18n), "Held by an app")
    }
    function test_accessible() {
        compare(T.accessible(true, all, "balanced", "performance", i18n),
                "Power mode: Balanced. Activate to switch to Performance")
        compare(T.accessible(true, ["balanced"], "balanced", "", i18n), "Power mode: Balanced")
        compare(T.accessible(false, all, "balanced", "", i18n), "Power modes not available here")
    }
}
