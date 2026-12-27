import QtQuick
import QtTest
import "../../desktop/plasma-spaces/contents/ui" as Spaces
import "pixels.js" as Pixels

// The flat runs of the ridge fill whole rows of screen pixels, wherever the bar puts it.
TestCase {
    id: test
    name: "LineRidge"
    when: windowShown
    width: 240
    height: 120
    visible: true

    readonly property real ratio: Window.window ? Window.window.devicePixelRatio : 1
    readonly property int whole: Math.max(1, Math.floor(ratio))

    // grabImage() crops with sizes that are not scaled, so what is looked at stays in the first half.
    Rectangle {
        id: sheet
        width: 240
        height: 120
        color: "#ffffff"
        Spaces.Ridge { id: ridge; count: 3; current: 1; lineColor: "#404040"; markColor: "#ffffff"; height: 26 }
    }

    // The first frame after a change can still be the one before it.
    function drawn(item) { wait(20); waitForRendering(item, 40) }
    function test_the_flat_runs_are_whole_pixels() {
        for (var i = 0; i < 9; i++) {
            ridge.x = i * 1.3
            ridge.y = 3 + i * 0.7
            drawn(sheet)
            var img = grabImage(sheet)
            // before the first peak and between the first two
            for (var x of [4, 27]) compare(Pixels.runs(img, Math.round((ridge.x + x) * ratio), Math.floor(50 * ratio), "#404040", false), [whole], x + " at " + ratio)
        }
    }
    function test_the_two_sides_of_a_peak_are_alike() {
        ridge.x = 0; ridge.y = 0
        drawn(sheet)
        var img = grabImage(sheet), top = Math.round(ridge.base * ratio) - Math.round(4 * ratio), middle = Math.round(15 * ratio)
        for (var i = 0; i < Math.round(9 * ratio); i++)
            compare(img.pixel(middle + i, top).r.toFixed(2), img.pixel(middle - 1 - i, top).r.toFixed(2), i + " at " + ratio)
    }
}
