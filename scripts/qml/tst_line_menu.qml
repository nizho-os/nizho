import QtQuick
import QtTest
import "../../desktop/plasma-quicksettings/contents/ui/parts" as P
import "pixels.js" as Pixels

// Thin lines are whole screen pixels at every scale: counted in the picture, not read from properties.
// On a real Wayland desktop at 125 % Screen.devicePixelRatio is 2 and the window's own value is 1.25; the
// windows of this test have one value for both, so scripts/test-qml-accent-copies.py keeps the first out of the menu by its name.
TestCase {
    id: test
    name: "LineMenu"
    when: windowShown
    width: 440
    height: 440
    visible: true

    readonly property real ratio: Window.window ? Window.window.devicePixelRatio : 1
    readonly property int whole: Math.max(1, Math.floor(ratio))      // rows of pixels one line takes

    P.Theme { id: light; dark: false }

    // grabImage() crops with sizes that are not scaled, so what is looked at stays in the first half of `sheet`.
    Rectangle {
        id: sheet
        width: 440
        height: 440
        color: "#ffffff"
    }

    Component {
        id: linesC
        Item {
            width: 60
            height: 200
            // Every place a line can have between two pixels at 1.25, 1.5 and 1.75.
            Repeater { model: 17; P.Line { required property int index; t: light; y: 4 + index * 11; width: 50 } }
        }
    }
    Component { id: tileC; P.Tile { t: light; width: 200; icon: ""; title: ""; detail: ""; arrowLabel: "Open" } }
    Component { id: frameC; P.MenuFrame { t: light; width: 201; height: 151 } }
    Component { id: labelC; P.Label { text: "Hill 12" } }

    function test_a_line_is_whole_pixels_wherever_it_is() {
        var o = createTemporaryObject(linesC, sheet)
        waitForRendering(o)
        var img = grabImage(sheet)
        compare(Pixels.runs(img, 20, Math.floor(200 * ratio), light.sub, false), Pixels.filled(17, whole), "at " + ratio)
    }

    function test_the_line_inside_a_tile_is_whole_pixels() {
        var o = createTemporaryObject(tileC, sheet)
        waitForRendering(o)
        var img = grabImage(sheet)
        compare(Pixels.runs(img, Math.round(30 * ratio), Math.floor(190 * ratio), light.ui, true), [whole], "at " + ratio)
    }

    function test_the_edge_of_the_menu_is_whole_pixels() {
        var o = createTemporaryObject(frameC, sheet)
        waitForRendering(o)
        var img = grabImage(sheet), middle = Math.round(100 * ratio)
        compare(Pixels.runs(img, middle, Math.floor(160 * ratio), light.edge, false), [whole, whole], "top and bottom at " + ratio)
        compare(Pixels.runs(img, middle, Math.floor(210 * ratio), light.edge, true), [whole, whole], "sides at " + ratio)
    }

    // As Plasma does it: the native renderer only where every glyph stands on whole pixels.
    function test_the_text_follows_the_window() {
        var o = createTemporaryObject(labelC, sheet)
        compare(o.renderType, ratio % 1 === 0 ? Text.NativeRendering : Text.QtRendering, "at " + ratio)
    }
}
