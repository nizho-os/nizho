import QtQuick
import QtTest
import "../../desktop/plasma-statuspill/contents/ui" as Pill
import "pixels.js" as Pixels

// The divider before the capture dots stays one screen pixel wide while the words left of it change their length.
TestCase {
    id: test
    name: "LinePill"
    when: windowShown
    width: 200
    height: 120
    visible: true

    readonly property real ratio: Window.window ? Window.window.devicePixelRatio : 1
    readonly property int whole: Math.max(1, Math.floor(ratio))

    // grabImage() crops with sizes that are not scaled, so what is looked at stays in the first half.
    Rectangle {
        id: sheet
        width: 200
        height: 120
        color: "#ffffff"
        Item {
            id: dots
            height: 26
            Pill.Hairline { x: 5; upright: true; height: 16; color: "#404040" }
        }
    }

    // The first frame after a change can still be the one before it.
    function drawn(item) { wait(20); waitForRendering(item, 40) }
    function test_the_divider_is_whole_pixels_wherever_the_words_end() {
        for (var i = 0; i < 9; i++) {
            dots.x = 7 + i * 1.3
            drawn(sheet)
            compare(Pixels.runs(grabImage(sheet), Math.round(8 * ratio), Math.floor(60 * ratio), "#404040", true), [whole], dots.x + " at " + ratio)
        }
    }
}
