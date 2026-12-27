import QtQuick
import QtTest
import "../../desktop/plasma-dot-brightness/contents/ui/text.js" as T

TestCase {
    name: "DotBrightnessText"

    function i18n(s) {
        var args = Array.prototype.slice.call(arguments, 1)
        return s.replace(/%(\d)/g, function (m, n) { return args[n - 1] })
    }
    function disp(name, label, internal, b, max) {
        return { name: name, label: label, isInternal: internal, brightness: b, max: max }
    }
    readonly property var panel: disp("display0", "Built-in Screen", true, 2000, 10000)
    readonly property var monitor: disp("display1", "Dell U2720Q", false, 30, 100)

    function test_the_built_in_display_is_picked_first_wherever_it_is_listed() {
        compare(T.pick([monitor, panel]).name, "display0")
        compare(T.pick([panel, monitor]).name, "display0")
    }
    function test_without_a_built_in_display_the_first_usable_one_is_picked() {
        compare(T.pick([monitor]).name, "display1")
        compare(T.pick([disp("x", "Broken", false, 5, 0), monitor]).name, "display1")
    }
    function test_no_usable_display_is_null() {
        compare(T.pick([]), null)
        compare(T.pick([disp("x", "Broken", true, 5, 0)]), null)
        compare(T.pick([disp("", "No name", true, 5, 10)]), null)
        compare(T.pick([disp("x", "No reading", true, undefined, 10)]), null)
        compare(T.pick([disp("x", "No range", true, 5, undefined)]), null)
    }
    function test_adjustable_needs_plasma_to_say_so_and_a_display() {
        verify(T.adjustable(true, panel))
        verify(!T.adjustable(false, panel))
        verify(!T.adjustable(undefined, panel))
        verify(!T.adjustable(true, null))
    }
    function test_percent_is_what_the_display_reports() {
        compare(T.percent(panel), 20)
        compare(T.percent(disp("a", "", true, 64, 100)), 64)
        compare(T.percent(disp("a", "", true, 1, 10000)), 0)
        compare(T.percent(disp("a", "", true, 12000, 10000)), 100)
    }
    function test_lit_dots() {
        compare(T.lit(64, 24), 15)
        compare(T.lit(0, 24), 0)
        compare(T.lit(100, 24), 24)
        compare(T.lit(150, 24), 24)
        compare(T.lit(-3, 24), 0)
    }
    function test_a_step_is_about_four_percent_from_the_reported_level() {
        compare(T.stepValue(panel, 1), 2400)
        compare(T.stepValue(panel, -1), 1600)
        compare(T.stepValue(panel, 1, 3), 3200)
        compare(T.stepValue(disp("a", "", true, 64, 100), 1), 68)
        compare(T.stepValue(disp("a", "", true, 98, 100), 1), 100)
    }
    function test_a_step_never_turns_the_backlight_fully_off() {
        compare(T.stepValue(disp("a", "", true, 3, 100), -1), 1)
        compare(T.stepValue(disp("a", "", true, 50, 100), -50), 1)
        compare(T.valueFor(panel, 0), 1)
        compare(T.valueFor(disp("a", "", true, 1, 10), 0), 1)
    }
    function test_a_value_is_a_whole_number_inside_the_range() {
        compare(T.valueFor(panel, 33), 3300)
        compare(T.valueFor(disp("a", "", true, 5, 255), 50), 128)
        compare(T.valueFor(panel, 400), 10000)
    }
    function test_a_click_picks_the_dot_under_it() {
        compare(T.dotAt(0, 12, 24), 0)
        compare(T.dotAt(11.9, 12, 24), 0)
        compare(T.dotAt(12, 12, 24), 1)
        compare(T.dotAt(283, 12, 24), 23)
        compare(T.dotAt(-20, 12, 24), 0)
        compare(T.dotAt(900, 12, 24), 23)
    }
    function test_the_last_dot_is_full_brightness_and_the_first_is_one_dot() {
        compare(T.dotValue(panel, 23, 24), 10000)
        compare(T.dotValue(panel, 0, 24), 417)
        compare(T.dotValue(panel, 11, 24), 5000)
    }
    function test_the_foot_is_the_percentage_and_names_a_display_that_is_not_the_built_in_one() {
        compare(T.foot(panel, i18n), "20%")
        compare(T.foot(monitor, i18n), "30% \u00b7 Dell U2720Q")
        compare(T.foot(disp("a", "", false, 30, 100), i18n), "30%")
    }
    function test_words() {
        compare(T.unavailable(i18n), "NOT ADJUSTABLE HERE")
        compare(T.name(panel, i18n), "Display brightness, Built-in Screen")
        compare(T.name(null, i18n), "Display brightness, not adjustable here")
        compare(T.description(panel, i18n), "20 percent")
        compare(T.description(null, i18n), "")
    }
    function test_the_name_does_not_change_with_the_level() {
        compare(T.name(disp("display0", "Built-in Screen", true, 100, 10000), i18n),
                T.name(disp("display0", "Built-in Screen", true, 9000, 10000), i18n))
    }
}
