import QtQuick
import QtTest
import org.nizho.widgets as Widgets
import "../../desktop/plasma-ribbon-common/Words.js" as W
import "../../desktop/plasma-ribbon-common/Icons.js" as Icons

TestCase {
    name: "RibbonWords"

    function i18n(s) {
        var args = Array.prototype.slice.call(arguments, 1)
        return s.replace(/%(\d)/g, function (m, n) { return args[n - 1] })
    }
    function caption(has, state, plugged, msec, percent, threshold) {
        return W.batteryCaption(has, state, plugged, msec, percent, threshold, i18n)
    }

    function test_battery_captions_of_the_stills() {
        compare(caption(true, "discharging", false, 220 * 60000, 78, 100), "About 3 h 40 min left")
        compare(caption(true, "discharging", false, 25 * 60000, 12, 100), "About 25 min left")
        compare(caption(true, "discharging", false, 0, 78, 100), "Working out time left")
        compare(caption(true, "charging", true, 0, 64, 100), "Charging")
        compare(caption(true, "full", true, 0, 100, 100), "Plugged in, full")
        compare(caption(true, "idle", true, 0, 80, 80), "Charge limit 80%")
        compare(caption(true, "full", true, 0, 80, 80), "Charge limit 80%")
    }
    function test_battery_other_states() {
        compare(caption(false, "idle", true, 0, 0, 0), "No battery")
        compare(caption(true, "idle", true, 0, 50, 100), "Plugged in, not charging")
        compare(caption(true, "idle", false, 0, 50, 100), "Not charging")
        compare(caption(true, "discharging", false, 30000, 1, 100), "Less than a minute left")
    }
    function test_battery_icon_and_low() {
        compare(W.batteryIcon(true, "charging", true), "lightning")
        compare(W.batteryIcon(true, "full", true), "plug")
        compare(W.batteryIcon(true, "discharging", false), "")
        compare(W.batteryIcon(false, "idle", true), "")
        verify(Widgets.BatteryMath.isLow(true, "discharging", 20))
        verify(!Widgets.BatteryMath.isLow(true, "discharging", 21))
        verify(!Widgets.BatteryMath.isLow(true, "charging", 5))
        verify(!Widgets.BatteryMath.isLow(false, "discharging", 0))
    }
    function test_other_devices() {
        var rows = [{ PrettyName: "Battery", Percent: 100, IsPowerSupply: true },
                    { PrettyName: "Mouse", Percent: 64, IsPowerSupply: false }]
        var got = Widgets.BatteryMath.peripherals(rows)
        compare(got.length, 1)
        compare(got[0].name, "Mouse")
        compare(got[0].percent, 64)
    }
    function test_world_clock_lines() {
        var ist = 19800
        compare(W.cityLine(0, ist, 0, i18n), "5 h 30 min behind")
        compare(W.cityLine(9 * 3600, ist, 1, i18n), "Tomorrow, 3 h 30 min ahead")
        compare(W.cityLine(-5 * 3600, ist, -1, i18n), "Yesterday, 10 h 30 min behind")
        compare(W.cityLine(ist, ist, 0, i18n), "Same time")
        compare(W.difference(9 * 3600, ist, i18n), "3 h 30 min ahead")
        compare(W.dayWord(0, i18n), "Today")
    }
    function test_month_grid() {
        var g = Widgets.TimeMath.monthGrid(new Date(2026, 11, 18), 0)
        compare(g.lead, 2)
        compare(g.days, 31)
        compare(g.rows, 5)
        compare(Widgets.TimeMath.monthGrid(new Date(2026, 11, 1), 1).lead, 1)
        compare(Widgets.TimeMath.monthGrid(new Date(2027, 1, 1), 1).rows, 4)
    }
    function test_every_icon_a_word_names_exists() {
        var names = ["lightning", "plug", W.modeIcon("power-saver"), W.modeIcon("balanced"), W.modeIcon("performance")]
        for (var i = 0; i < names.length; i++)
            verify(Icons.source(names[i], "#111111").indexOf("data:image/svg+xml") === 0, names[i])
        compare(Icons.source("no-such", "#111111"), "")
    }
}
