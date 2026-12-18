import QtQuick
import QtTest
import "../../desktop/plasma-dot-common"

TestCase {
    name: "DotColours"
    width: 100
    height: 100
    when: windowShown

    Rectangle { id: probe }

    // Alpha bytes of the wall's translucent colours, per kind and mode: [sub, dim].
    readonly property var alphas: ({
        "w-light": [255, 0x21], "w-dark": [255, 0x26],
        "inv-light": [255, 0x33], "inv-dark": [255, 0x26],
        "acc-light": [0x9E, 0x33], "acc-dark": [0x9E, 0x33]
    })

    function test_every_colour_is_a_valid_qml_colour_with_the_expected_alpha() {
        for (var key in alphas) {
            var parts = key.split("-")
            var c = Dot.colours(parts[0], parts[1] === "dark")
            var props = ["bg", "fg", "sub", "dim"]
            for (var i = 0; i < props.length; i++) {
                probe.color = "#123456"
                probe.color = c[props[i]]
                verify(!Qt.colorEqual(probe.color, "#123456") || c[props[i]] === "#123456", key + " " + props[i] + " not applied")
                var want = i === 2 ? alphas[key][0] : i === 3 ? alphas[key][1] : 255
                fuzzyCompare(probe.color.a, want / 255, 1 / 255, key + " " + props[i])
            }
        }
    }
}
