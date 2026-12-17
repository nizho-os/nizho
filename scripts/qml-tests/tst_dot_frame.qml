import QtQuick
import QtTest
import QtQuick.Layouts
import "../../desktop/plasma-dot-common"

TestCase {
    name: "DotFrame"
    width: 400
    height: 400
    when: windowShown

    Component {
        id: frameC
        DotFrame {
            property alias inner: tile
            Rectangle { id: tile; anchors.fill: parent; color: "red" }
        }
    }

    function make(cols, rows, w, h) {
        var f = createTemporaryObject(frameC, this, { cols: cols, rows: rows, width: w, height: h })
        verify(f)
        return f
    }

    function test_base_size_is_the_wall_size() {
        var f = make(1, 1, 118, 118)
        compare(f.baseW, 118)
        compare(f.baseH, 118)
        var wide = make(3, 1, 382, 118)
        compare(wide.baseW, 382)
        compare(wide.baseH, 118)
        compare(Dot.frameSize(2, 2).w, 250)
    }
    function test_square_at_its_own_size() {
        var f = make(1, 1, 118, 118)
        compare(f.s, 1)
        compare(f.inner.width, 118)
        compare(f.inner.height, 118)
    }
    function test_wide_frame_for_a_one_by_one_tile_scales_by_the_height() {
        var f = make(1, 1, 236, 118)
        compare(f.s, 1)
        compare(f.inner.width, 118)
    }
    function test_big_frame_scales_up_and_the_canvas_stays_base_size() {
        var f = make(1, 1, 300, 300)
        fuzzyCompare(f.s, 300 / 118, 0.0001)
        compare(f.inner.width, 118)
        compare(f.inner.height, 118)
        var canvas = f.inner.parent
        compare(canvas.width, 118)
        compare(canvas.height, 118)
        fuzzyCompare(canvas.scale, f.s, 0.0001)
    }
    function test_small_frame_scales_down() {
        var f = make(1, 1, 90, 90)
        fuzzyCompare(f.s, 90 / 118, 0.0001)
    }
    function test_layout_hints() {
        var f = make(3, 1, 382, 118)
        compare(f.Layout.preferredWidth, 382)
        compare(f.Layout.minimumWidth, 382 * 0.75)
        compare(f.Layout.minimumHeight, 118 * 0.75)
    }
}
