import QtQuick
import QtTest
import "../../desktop/plasma-dot-volume/contents/ui/text.js" as T

TestCase {
    name: "DotVolumeText"

    function i18n(s) {
        var args = Array.prototype.slice.call(arguments, 1)
        return s.replace(/%(\d)/g, function (m, n) { return args[n - 1] })
    }
    readonly property int normal: 65536

    function test_a_missing_sink_and_the_null_card_are_not_outputs() {
        verify(!T.present(null))
        verify(!T.present(undefined))
        verify(!T.present({ name: "auto_null" }))
        verify(T.present({ name: "alsa_output.pci-0000_00_1f.3.analog-stereo" }))
    }
    function test_percent_is_of_the_normal_volume_and_goes_to_150() {
        compare(T.percent(normal * 0.4, normal), 40)
        compare(T.percent(normal, normal), 100)
        compare(T.percent(98304, normal), 150)
        compare(T.percent(normal * 3, normal), 150)
        compare(T.percent(0, normal), 0)
        compare(T.percent(undefined, normal), 0)
        compare(T.percent(1000, 0), 0)
    }
    function test_dots_follow_the_level_up_to_100_and_none_when_muted() {
        compare(T.lit(40, false, 10), 4)
        compare(T.lit(45, false, 10), 5)
        compare(T.lit(100, false, 10), 10)
        compare(T.lit(150, false, 10), 10)
        compare(T.lit(0, false, 10), 0)
        compare(T.lit(80, true, 10), 0)
    }
    function test_number_and_caption() {
        compare(T.number(true, 40), "40")
        compare(T.number(true, 150), "150")
        compare(T.number(false, 40), "--")
        compare(T.caption(true, false, i18n), "VOLUME")
        compare(T.caption(true, true, i18n), "MUTED")
        compare(T.caption(false, false, i18n), "NO OUTPUT")
        compare(T.caption(false, true, i18n), "NO OUTPUT")
    }
    function test_steps_never_raise_past_100_and_down_always_works() {
        compare(T.stepTo(40, 1), 45)
        compare(T.stepTo(40, -1), 35)
        compare(T.stepTo(98, 1), 100)
        compare(T.stepTo(100, 1), 100)
        compare(T.stepTo(120, 1), 120)
        compare(T.stepTo(120, -1), 115)
        compare(T.stepTo(3, -1), 0)
        compare(T.stepTo(40, 1, 3), 55)
    }
    function test_clicks() {
        compare(T.dotAt(0, 12, 10), 0)
        compare(T.dotAt(115, 12, 10), 9)
        compare(T.dotAt(500, 12, 10), 9)
        compare(T.dotAt(-5, 12, 10), 0)
        compare(T.dotPercent(0, 10), 10)
        compare(T.dotPercent(3, 10), 40)
        compare(T.dotPercent(9, 10), 100)
    }
    function test_raw_value() {
        compare(T.raw(100, 65536), 65536)
        compare(T.raw(40, 65536), 26214)
        compare(T.raw(0, 65536), 0)
    }
    function test_screen_reader_words() {
        compare(T.name(true, i18n), "Volume")
        compare(T.name(false, i18n), "Volume, no output device")
        compare(T.description(true, false, 40, i18n), "40 percent")
        compare(T.description(true, true, 40, i18n), "Muted, 40 percent")
        compare(T.description(false, false, 0, i18n), "")
        compare(T.name(true, i18n), T.name(true, i18n))
    }
}
