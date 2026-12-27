import QtQuick
import QtTest
import "../qml/WidgetPx.js" as DotPx
import "../../desktop/plasma-dot-common"

TestCase {
    name: "DotCells"
    width: 900
    height: 300
    when: windowShown
    visible: true

    readonly property color lit: "#00ff00"
    readonly property color other: "#0000ff"
    readonly property color backdrop: "#ff00ff"

    Component {
        id: stageC
        Item {
            property alias cells: c
            width: DotPx.stage(120, Screen.devicePixelRatio); height: DotPx.stage(60, Screen.devicePixelRatio)
            Rectangle { anchors.fill: parent; color: "#ff00ff" }
            DotCells { id: c; colors: ({ fg: "#00ff00", dim: "#0000ff" }) }
        }
    }

    function make(dots) {
        var s = createTemporaryObject(stageC, this)
        verify(s)
        s.cells.dots = dots
        return s
    }
    function rects(cells) {
        var r = []
        for (var i = 0; i < cells.children.length; i++)
            if (cells.children[i].radius !== undefined) r.push(cells.children[i])
        return r
    }

    function test_empty_array_draws_nothing() {
        var s = make([])
        compare(s.cells.cellCount, 0)
        compare(rects(s.cells).length, 0)
        s.cells.dots = undefined
        compare(s.cells.cellCount, 0)
    }

    function test_every_dot_is_a_whole_device_pixel() {
        var d = Screen.devicePixelRatio
        var s = make([{ x: 10.3, y: 7.7, d: 8, c: "fg" }, { x: 30, y: 20.5, d: 9.4, c: "dim" }, { x: 55.1, y: 31, d: 0.1, c: "fg" }])
        var r = rects(s.cells)
        compare(r.length, 3)
        for (var i = 0; i < r.length; i++) {
            fuzzyCompare(r[i].width * d, Math.round(r[i].width * d), 0.0001, "width " + i)
            fuzzyCompare(r[i].x * d, Math.round(r[i].x * d), 0.01, "x " + i)
            fuzzyCompare(r[i].y * d, Math.round(r[i].y * d), 0.01, "y " + i)
            verify(r[i].width * d >= 1 - 0.0001, "at least one device pixel " + i)
        }
        compare(r[0].width * d, Math.round(8 * d))
    }

    function test_colour_tokens_and_plain_colours() {
        var s = make([{ x: 10, y: 10, d: 10, c: "fg" }, { x: 30, y: 10, d: 10, c: "dim" }, { x: 50, y: 10, d: 10, c: "#ff0000" }])
        waitForRendering(s)
        var img = grabImage(s), d = Screen.devicePixelRatio
        verify(DotPx.same(DotPx.px(img, 10, 10, d), lit), "fg token")
        verify(DotPx.same(DotPx.px(img, 30, 10, d), other), "dim token")
        verify(DotPx.same(DotPx.px(img, 50, 10, d), "#ff0000"), "plain colour")
        verify(DotPx.same(DotPx.px(img, 20, 10, d), backdrop), "gap")
    }

    function test_changing_a_token_recolours() {
        var s = make([{ x: 10, y: 10, d: 10, c: "fg" }])
        s.cells.colors = ({ fg: "#ffff00" })
        waitForRendering(s)
        verify(DotPx.same(DotPx.px(grabImage(s), 10, 10, Screen.devicePixelRatio), "#ffff00"))
    }
}
