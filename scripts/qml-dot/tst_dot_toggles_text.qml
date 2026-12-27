import QtQuick
import QtTest
import "../../desktop/plasma-dot-toggles/contents/ui/text.js" as T

TestCase {
    name: "DotTogglesText"

    function i18n(s) { return s }
    function sys(w, d, n, m) {
        return { wifi: { available: w[0], on: w[1] }, dnd: { available: d[0], on: d[1] },
                 night: { available: n[0], on: n[1] }, mic: { available: m[0], on: m[1] } }
    }
    readonly property var allOn: sys([true, true], [true, false], [true, true], [true, false])

    function test_modes() {
        compare(T.mode(true, true), "on")
        compare(T.mode(true, false), "off")
        compare(T.mode(false, true), "na")
        compare(T.mode(true, undefined), "na")
        compare(T.mode(undefined, true), "na")
        compare(T.mode(true, "yes"), "na")
    }
    function test_the_order_is_the_walls() {
        var l = T.items(allOn, i18n)
        compare(l.map(function (x) { return x.id }).join(), "wifi,dnd,night,mic")
        compare(l.map(function (x) { return x.icon }).join(), "wifi,moon,sun,mic")
        compare(l.map(function (x) { return x.mode }).join(), "on,off,on,off")
    }
    function test_a_muted_microphone_is_an_on_square_with_the_crossed_out_icon() {
        var l = T.items(sys([true, true], [true, false], [true, true], [true, true]), i18n)
        compare(l[3].mode, "on")
        compare(l[3].icon, "mic-off")
        compare(l[3].name, "Mute the default microphone")
    }
    function test_nothing_unread_is_shown_as_on_or_off() {
        var l = T.items({}, i18n)
        for (var i = 0; i < 4; i++) {
            compare(l[i].mode, "na")
            verify(l[i].name !== "")
        }
        l = T.items(sys([true, undefined], [true, null], [undefined, true], [false, false]), i18n)
        compare(l.map(function (x) { return x.mode }).join(), "na,na,na,na")
    }
    function test_an_unavailable_switch_says_why() {
        var l = T.items(sys([false, false], [true, false], [false, false], [false, false]), i18n)
        verify(l[0].description.indexOf("Not available") === 0)
        compare(l[1].description, "")
        verify(l[2].description.indexOf("System Settings") > 0)
        verify(l[3].description.indexOf("microphone") > 0)
    }
    function test_focus_moves_on_the_grid_and_skips_unavailable_squares() {
        var l = T.items(allOn, i18n)
        compare(T.neighbour(l, 0, 1, 0), 1)
        compare(T.neighbour(l, 0, 0, 1), 2)
        compare(T.neighbour(l, 3, -1, 0), 2)
        compare(T.neighbour(l, 3, 0, -1), 1)
        compare(T.neighbour(l, 0, -1, 0), 0)
        compare(T.neighbour(l, 0, 0, -1), 0)
        compare(T.neighbour(l, 3, 1, 0), 3)
        l = T.items(sys([true, true], [false, false], [false, false], [true, false]), i18n)
        compare(T.neighbour(l, 0, 1, 0), 0)
        compare(T.neighbour(l, 0, 0, 1), 0)
        compare(T.neighbour(l, 3, -1, 0), 3)
    }
    function test_the_first_square_that_takes_focus() {
        compare(T.first(T.items(allOn, i18n)), 0)
        compare(T.first(T.items(sys([false, 0], [true, false], [true, false], [true, false]), i18n)), 1)
        compare(T.first(T.items({}, i18n)), -1)
    }
}
