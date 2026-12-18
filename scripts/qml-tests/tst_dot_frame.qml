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
        var f = make(1, 1, 192, 192)
        compare(f.baseW, 192)
        compare(f.baseH, 192)
        var wide = make(3, 1, 608, 192)
        compare(wide.baseW, 608)
        compare(wide.baseH, 192)
        compare(Dot.frameSize(2, 2).w, 400)
    }
    function test_square_at_its_own_size() {
        var f = make(1, 1, 192, 192)
        compare(f.s, 1)
        compare(f.inner.width, 192)
        compare(f.inner.height, 192)
    }
    function test_a_wide_frame_for_one_tile_keeps_scale_one_and_centres_on_whole_pixels() {
        var f = make(1, 1, 250, 192)
        compare(f.s, 1)
        var canvas = f.inner.parent
        compare(canvas.x, 29)       // round((250 - 192) / 2)
        compare(canvas.y, 0)
        compare(f.inner.width, 192)
    }
    function test_scale_is_never_a_fraction() {
        compare(make(1, 1, 250, 250).s, 1)
        compare(make(1, 1, 383, 383).s, 1)
        compare(make(1, 1, 384, 384).s, 2)
        compare(make(1, 1, 400, 400).s, 2)
        compare(make(1, 1, 577, 577).s, 3)
        compare(make(1, 1, 300, 600).s, 1)
    }
    function test_scale_two_fills_exactly_and_the_canvas_stays_base_size() {
        var f = make(1, 1, 400, 400)
        compare(f.s, 2)
        var canvas = f.inner.parent
        compare(canvas.width, 192)
        compare(canvas.height, 192)
        compare(canvas.scale, 2)
        compare(canvas.transformOrigin, Item.TopLeft)
        compare(canvas.x, 8)        // round((400 - 384) / 2)
        compare(canvas.y, 8)
    }
    function test_a_frame_smaller_than_the_tile_still_draws_it_at_scale_one() {
        var f = make(1, 1, 90, 90)
        compare(f.s, 1)
    }
    function test_canvas_position_is_a_whole_number_for_odd_leftovers() {
        var f = make(1, 1, 257, 193)
        var c = f.inner.parent
        compare(c.x, Math.round(c.x))
        compare(c.y, Math.round(c.y))
    }
    function test_layout_hints_are_the_base_size() {
        var f = make(3, 1, 608, 192)
        compare(f.Layout.preferredWidth, 608)
        compare(f.Layout.minimumWidth, 608)
        compare(f.Layout.minimumHeight, 192)
    }
}
