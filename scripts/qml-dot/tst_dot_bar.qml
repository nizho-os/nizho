import QtQuick
import QtTest
import "../qml/WidgetPx.js" as DotPx
import "../../desktop/plasma-dot-common"

TestCase {
    name: "DotBar"
    width: 900
    height: 300
    when: windowShown
    visible: true

    readonly property color lit: "#00ff00"
    readonly property color dimmed: "#0000ff"
    readonly property color backdrop: "#ff00ff"

    Component {
        id: stageC
        Item {
            property alias bar: b
            property int count: 30
            property real on: 10
            width: DotPx.stage(380, Screen.devicePixelRatio); height: DotPx.stage(40, Screen.devicePixelRatio)
            Rectangle { anchors.fill: parent; color: "#ff00ff" }
            DotBar { id: b; x: 8; y: 8; count: parent.count; on: parent.on; fg: "#00ff00"; dim: "#0000ff" }
        }
    }

    function make(count, on) {
        var s = createTemporaryObject(stageC, this, { count: count, on: on })
        verify(s)
        return s
    }
    // Centre of dot i on the stage, in logical pixels.
    function cx(i) { return 8 + i * 12 + 4 }
    function cy() { return 8 + 4 }
    function at(img, x, y, c, what) {
        var p = DotPx.px(img, x, y, Screen.devicePixelRatio)
        verify(DotPx.same(p, c), what + ": got " + DotPx.text(p))
    }

    function test_size() {
        var b = make(30, 10).bar
        compare(b.width, 356)
        compare(b.height, 8)
        compare(make(1, 0).bar.width, 8)
    }

    function test_every_edge_is_a_whole_device_pixel() {
        var b = make(30, 10).bar, d = Screen.devicePixelRatio
        fuzzyCompare(b.width * d, Math.round(b.width * d), 0.0001)
        fuzzyCompare(b.height * d, Math.round(b.height * d), 0.0001)
        var dots = b.children
        for (var i = 0; i < dots.length; i++) {
            if (dots[i].width === undefined || dots[i].radius === undefined) continue
            fuzzyCompare(dots[i].x * d, Math.round(dots[i].x * d), 0.01, "x of dot " + i)   // 0.002 device px of float guard
            fuzzyCompare(dots[i].width * d, Math.round(dots[i].width * d), 0.0001, "width of dot " + i)
        }
    }

    function test_zero_dots_has_no_width() {
        var b = make(0, 0).bar
        compare(b.width, 0)
        compare(b.implicitWidth, 0)
    }

    function test_lit_dots_are_fg_and_unlit_are_dim() {
        var s = make(30, 10)
        waitForRendering(s)
        var img = grabImage(s)
        at(img, cx(0), cy(), lit, "first dot lit")
        at(img, cx(9), cy(), lit, "tenth dot lit")
        at(img, cx(10), cy(), dimmed, "eleventh dot dim")
        at(img, cx(29), cy(), dimmed, "last dot dim")
        at(img, 8 + 10, cy(), backdrop, "gap between dots")
    }

    function test_on_is_clamped() {
        var s = make(30, -1)
        compare(s.bar.lit, 0)
        waitForRendering(s)
        at(grabImage(s), cx(0), cy(), dimmed, "nothing lit")
        s = make(30, 99)
        compare(s.bar.lit, 30)
        waitForRendering(s)
        at(grabImage(s), cx(29), cy(), lit, "all lit")
    }

    function test_progress_bar_role() {
        var b = make(30, 10).bar
        compare(b.Accessible.role, Accessible.ProgressBar)
    }
}
