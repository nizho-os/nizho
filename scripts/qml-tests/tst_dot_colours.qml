import QtQuick
import QtTest
import "../../desktop/plasma-dot-common"

TestCase {
    name: "DotColours"
    width: 100
    height: 100
    when: windowShown

    Rectangle { id: probe }

    // Every colour token is solid: sub and dim are the wall's translucent colours already blended over their tile.
    function test_every_colour_is_valid_and_has_alpha_ff() {
        var kinds = ["w", "inv", "acc"], props = ["bg", "fg", "sub", "dim"]
        for (var k = 0; k < kinds.length; k++)
            for (var d = 0; d < 2; d++) {
                var c = Dot.colours(kinds[k], d === 1)
                for (var i = 0; i < props.length; i++) {
                    var key = kinds[k] + (d ? "-dark " : "-light ") + props[i]
                    verify(/^#[0-9A-Fa-f]{6}$/.test(c[props[i]]), key + " is not #RRGGBB: " + c[props[i]])
                    probe.color = "#123456"
                    probe.color = c[props[i]]
                    compare(probe.color.a, 1, key)
                    verify(!Qt.colorEqual(probe.color, "#123456") || c[props[i]] === "#123456", key + " not applied")
                }
            }
    }

    // Measured from the still: the values the widgets use.
    function test_sub_and_dim_are_the_measured_solids() {
        compare(Dot.colours("w", false).dim, "#DFDFDF")
        compare(Dot.colours("w", true).dim, "#363636")
        compare(Dot.colours("acc", false).sub, "#612813")
    }
}
