import QtQuick
import QtTest
import "../../desktop/plasma-statuspill/contents/ui/Anchor.js" as Anchor

// The anchor the bar reports to nizho-privacy-dots: where the dot row sits on its screen.
TestCase {
    name: "Anchor"

    function test_valid() {
        compare(Anchor.args("eDP-1", 900, 18, 1000, 36, true), ["eDP-1", 100, 18, 36, true])
    }

    function test_rounds() {
        compare(Anchor.args("HDMI-A-1", 899.6, 17.5, 1000.2, 35.6, false), ["HDMI-A-1", 101, 18, 36, false])
    }

    function test_bad_screen_names() {
        compare(Anchor.args("", 900, 18, 1000, 36, true), null)
        compare(Anchor.args("eDP 1", 900, 18, 1000, 36, true), null)
        compare(Anchor.args("a|b", 900, 18, 1000, 36, true), null)
        compare(Anchor.args("x".repeat(65), 900, 18, 1000, 36, true), null)
        compare(Anchor.args(undefined, 900, 18, 1000, 36, true), null)
        verify(Anchor.args("x".repeat(64), 900, 18, 1000, 36, true) !== null)
    }

    function test_out_of_range_numbers() {
        compare(Anchor.args("eDP-1", 1100, 18, 1000, 36, true), null)   // right edge past the window: negative
        compare(Anchor.args("eDP-1", 900, -1, 1000, 36, true), null)
        compare(Anchor.args("eDP-1", 900, 18, 1000, -5, true), null)
        compare(Anchor.args("eDP-1", -20000, 18, 1000, 36, true), null)  // over 16384
        compare(Anchor.args("eDP-1", NaN, 18, 1000, 36, true), null)
    }

    function test_key() {
        var a = Anchor.args("eDP-1", 900, 18, 1000, 36, true)
        compare(Anchor.key(a), "eDP-1|100|18|36|true")
        compare(Anchor.key(Anchor.args("eDP-1", 900, 18, 1000, 36, true)), Anchor.key(a))
        verify(Anchor.key(Anchor.args("eDP-1", 899, 18, 1000, 36, true)) !== Anchor.key(a))
        compare(Anchor.key(null), "")
    }
}
