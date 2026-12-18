import QtQuick
import QtTest
import "../../desktop/plasma-dot-common"

TestCase {
    name: "DotBar"
    width: 400
    height: 100
    when: windowShown
    visible: true

    Component {
        id: stageC
        Item {
            property alias bar: b
            property int count: 30
            property real on: 10
            width: 380; height: 40
            Rectangle { anchors.fill: parent; color: "#ff00ff" }
            DotBar { id: b; x: 10; y: 10; count: parent.count; on: parent.on; fg: "#00ff00"; dim: "#0000ff" }
        }
    }

    function make(count, on) {
        var s = createTemporaryObject(stageC, this, { count: count, on: on })
        verify(s)
        return s
    }
    function near(a, b) { return Math.abs(a - b) <= 1 }
    function colourAt(img, x, y, r, g, b) { return near(img.red(x, y), r) && near(img.green(x, y), g) && near(img.blue(x, y), b) }
    // Centre of dot i on the stage.
    function cx(i) { return 10 + i * 12 + 4 }

    function test_size() {
        var b = make(30, 10).bar
        compare(b.width, 356)
        compare(b.height, 8)
        compare(make(1, 0).bar.width, 8)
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
        verify(colourAt(img, cx(0), 14, 0, 255, 0), "first dot lit")
        verify(colourAt(img, cx(9), 14, 0, 255, 0), "tenth dot lit")
        verify(colourAt(img, cx(10), 14, 0, 0, 255), "eleventh dot dim")
        verify(colourAt(img, cx(29), 14, 0, 0, 255), "last dot dim")
        verify(colourAt(img, 10 + 8 + 2, 14, 255, 0, 255), "gap between dots")
    }

    function test_on_is_clamped() {
        var s = make(30, -1)
        compare(s.bar.lit, 0)
        waitForRendering(s)
        verify(colourAt(grabImage(s), cx(0), 14, 0, 0, 255), "nothing lit")
        s = make(30, 99)
        compare(s.bar.lit, 30)
        waitForRendering(s)
        verify(colourAt(grabImage(s), cx(29), 14, 0, 255, 0), "all lit")
    }

    function test_progress_bar_role() {
        var b = make(30, 10).bar
        compare(b.Accessible.role, Accessible.ProgressBar)
    }
}
