import QtQuick
import QtTest
import "../../desktop/plasma-launcher/contents/ui" as Launcher
import "pixels.js" as Pixels

// The border of the launcher's search field and of the row the keyboard is on: whole screen pixels on all four sides.
TestCase {
    id: test
    name: "LineLauncher"
    when: windowShown
    width: 240
    height: 160
    visible: true

    readonly property real ratio: Window.window ? Window.window.devicePixelRatio : 1

    // grabImage() crops with sizes that are not scaled, so what is looked at stays in the first half.
    Rectangle {
        id: sheet
        width: 240
        height: 160
        color: "#ffffff"
        Launcher.CutRect { id: field; width: 90.4; height: 33.7; cut: 6; color: "#ffffff"; borderColor: "#404040" }
    }

    // The first frame after a change can still be the one before it.
    function drawn(item) { wait(20); waitForRendering(item, 40) }
    function test_the_border_is_whole_pixels_on_all_sides_data() { return [{ tag: "1", width: 1 }, { tag: "2", width: 2 }] }
    function test_the_border_is_whole_pixels_on_all_sides(data) {
        field.borderWidth = data.width
        var whole = Math.max(1, Math.floor(data.width * ratio))
        for (var i = 0; i < 9; i++) {
            field.x = 2 + i * 1.3
            field.y = 2 + i * 0.7
            drawn(sheet)
            var img = grabImage(sheet)
            compare(Pixels.runs(img, Math.round((field.x + 45) * ratio), Math.floor(60 * ratio), "#404040", false), [whole, whole], "top and bottom at " + ratio)
            compare(Pixels.runs(img, Math.round((field.y + 17) * ratio), Math.floor(118 * ratio), "#404040", true), [whole, whole], "sides at " + ratio)
        }
    }
    function test_without_a_border_nothing_is_drawn_around_it() {
        field.borderWidth = 0; field.x = 2; field.y = 2; field.color = "#404040"
        drawn(sheet)
        var n = Pixels.runs(grabImage(sheet), Math.round(19 * ratio), Math.floor(118 * ratio), "#404040", true)
        field.color = "#ffffff"
        compare(n.length, 1)
        // up to one soft pixel at each end
        verify(Math.abs(n[0] - 90.4 * ratio) <= 2, n[0] + " at " + ratio)
    }
}
