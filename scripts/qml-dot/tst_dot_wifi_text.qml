import QtQuick
import QtTest
import "../../desktop/plasma-dot-wifi/contents/ui/text.js" as T

TestCase {
    name: "DotWifiText"

    function i18n(s) {
        var args = Array.prototype.slice.call(arguments, 1)
        return s.replace(/%(\d)/g, function (m, n) { return args[n - 1] })
    }
    readonly property var home: ({ ssid: "HomeNet-5G", name: "HomeNet-5G 1", activating: false })

    function test_states() {
        compare(T.state(true, true, home), "connected")
        compare(T.state(true, true, null), "idle")
        compare(T.state(true, true, undefined), "idle")
        compare(T.state(true, false, home), "off")
        compare(T.state(true, false, null), "off")
        compare(T.state(false, true, null), "noadapter")
        compare(T.state(false, false, home), "noadapter")
        compare(T.state(true, true, { ssid: "x", name: "x", activating: true }), "connecting")
    }
    function test_a_value_that_was_not_read_is_unknown_never_a_guess() {
        compare(T.state(undefined, true, null), "unknown")
        compare(T.state(true, undefined, null), "unknown")
        compare(T.state(null, null, null), "unknown")
        compare(T.state("true", true, null), "unknown")
        compare(T.foot("unknown", null, true, i18n), "UNKNOWN")
        compare(T.accessible("unknown", null, true, i18n), "Wi-Fi, state unknown")
    }
    function test_feet() {
        compare(T.foot("noadapter", null, true, i18n), "NO WI-FI ADAPTER")
        compare(T.foot("off", null, true, i18n), "OFF")
        compare(T.foot("idle", null, true, i18n), "NOT CONNECTED")
        compare(T.foot("connecting", home, true, i18n), "CONNECTING")
        compare(T.foot("connected", home, true, i18n), "HomeNet-5G")
    }
    function test_the_name_can_be_hidden_and_a_missing_name_is_not_made_up() {
        compare(T.foot("connected", home, false, i18n), "CONNECTED")
        compare(T.foot("connected", { ssid: "", name: "", activating: false }, true, i18n), "CONNECTED")
        compare(T.foot("connected", { ssid: "", name: "Office", activating: false }, true, i18n), "Office")
        compare(T.foot("connected", null, true, i18n), "CONNECTED")
        compare(T.nameOf(null), "")
    }
    function test_a_name_needs_the_persons_choice_and_a_screen_that_is_not_shared() {
        verify(T.mayName(true, ""))
        var why = ["shared", "off", "unread", undefined, null]
        for (var i = 0; i < why.length; i++) {
            verify(!T.mayName(true, why[i]), String(why[i]))
            verify(!T.mayName(false, why[i]))
        }
        verify(!T.mayName(false, ""))
        verify(!T.mayName(undefined, ""))
    }
    function test_the_icon_is_lit_only_when_connected() {
        verify(T.lit("connected"))
        for (var s of ["unknown", "noadapter", "off", "idle", "connecting"])
            verify(!T.lit(s), s)
    }
    function test_screen_reader_words_follow_the_same_rules() {
        compare(T.accessible("connected", home, true, i18n), "Wi-Fi, connected to HomeNet-5G")
        compare(T.accessible("connected", home, false, i18n), "Wi-Fi, connected")
        compare(T.accessible("idle", null, true, i18n), "Wi-Fi, not connected")
        compare(T.accessible("off", null, true, i18n), "Wi-Fi, off")
        compare(T.accessible("noadapter", null, true, i18n), "Wi-Fi, no Wi-Fi adapter")
        compare(T.accessible("connecting", home, true, i18n), "Wi-Fi, connecting")
    }
}
