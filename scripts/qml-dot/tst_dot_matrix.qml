import QtQuick
import QtTest
import "../qml/WidgetPx.js" as DotPx
import "../../desktop/plasma-dot-common"

TestCase {
    name: "DotMatrix"
    width: 800
    height: 400
    when: windowShown
    visible: true

    Component {
        id: stageC
        Item {
            property alias num: n
            property string value: "8"
            property real maxWidth: -1
            width: DotPx.stage(320, Screen.devicePixelRatio); height: DotPx.stage(100, Screen.devicePixelRatio)
            Rectangle { anchors.fill: parent; color: "#ff00ff" }
            DotNumber { id: n; x: 8; y: 8; value: parent.value; fg: "#00ff00"; maxWidth: parent.maxWidth }
        }
    }

    function make(v, mw) {
        var s = createTemporaryObject(stageC, this, { value: v, maxWidth: mw === undefined ? -1 : mw })
        verify(s)
        return s
    }
    readonly property color lit: "#00ff00"
    readonly property color backdrop: "#ff00ff"
    function at(img, x, y, c, what) {
        var p = DotPx.px(img, x, y, Screen.devicePixelRatio)
        verify(DotPx.same(p, c), what + ": got " + DotPx.text(p))
    }

    function test_dot_counts() {
        compare(make("8").num.dotCount, 17)
        compare(make("1").num.dotCount, 10)
        compare(make("--").num.dotCount, 10)
    }

    function test_clock_text_is_300_by_84() {
        var n = make("16:32").num
        compare(n.implicitWidth, 300)
        compare(n.implicitHeight, 84)
        compare(n.glyphCount, 5)
    }

    function test_dot_centre_is_fg_and_the_gap_is_transparent() {
        var s = make("8")
        waitForRendering(s)
        var img = grabImage(s)
        // Row 0 of "8" is 01110: column 1 is lit, column 0 is not.
        at(img, 8 + 18, 8 + 6, lit, "dot centre")
        at(img, 8 + 6, 8 + 6, backdrop, "unlit cell")
        at(img, 8 + 24, 8 + 6, backdrop, "gap between two lit dots")
    }

    // A round dot has antialiased edge pixels, so "only two colours" cannot hold. What proves every dot sits on
    // whole device pixels is that they all rasterise to the same block of pixels.
    function test_every_dot_rasterises_to_the_same_pixels() {
        var s = make("16:32")
        waitForRendering(s)
        var img = grabImage(s), n = s.num
        var D = n.diameterDevice, P = n.pitchDevice, off = Math.floor((P - D) / 2)
        var ox = Math.round(8 * Screen.devicePixelRatio), oy = ox
        function block(cell) {
            var x0 = ox + cell.x * P + off, y0 = oy + cell.y * P + off, key = ""
            for (var y = 0; y < D; y++)
                for (var x = 0; x < D; x++) {
                    var p = DotPx.dev(img, x0 + x, y0 + y)
                    key += p.g + "," + p.r + ";"
                }
            return key
        }
        var cells = n.plan.cells, first = block(cells[0])
        verify(cells.length > 20)
        for (var i = 1; i < cells.length; i++)
            if (block(cells[i]) !== first)
                fail("dot " + i + " at cell " + cells[i].x + "," + cells[i].y + " is not rasterised like the first dot")
        // The centre pixel is solid text colour and the pixel just outside the block is the backdrop.
        var c = cells[0], mid = Math.floor(D / 2)
        verify(DotPx.same(DotPx.dev(img, ox + c.x * P + off + mid, oy + c.y * P + off + mid), lit))
        verify(DotPx.same(DotPx.dev(img, ox + c.x * P + off - 1, oy + c.y * P + off + mid), backdrop))
    }

    function test_dots_are_whole_device_pixels() {
        var n = make("16:32").num, d = Screen.devicePixelRatio
        fuzzyCompare(n.implicitWidth * d, Math.round(n.implicitWidth * d), 0.0001)
        fuzzyCompare(n.implicitHeight * d, Math.round(n.implicitHeight * d), 0.0001)
        fuzzyCompare(n.diameterDevice, Math.round(n.diameterDevice), 0.0001)
        verify(n.diameterDevice <= n.pitchDevice)
    }

    function test_unknown_character_warns_and_is_skipped() {
        ignoreWarning(new RegExp("DotNumber: no glyph for 'A'"))
        var n = make("1A").num
        compare(n.dotCount, 10)
        compare(n.glyphCount, 1)
    }

    function test_fit_uses_a_smaller_whole_pitch_and_keeps_every_glyph() {
        var full = make("100").num
        compare(full.implicitWidth, 204)
        var n = make("100", 152).num
        verify(n.implicitWidth <= 152, "width " + n.implicitWidth)
        compare(n.glyphCount, 3)
        compare(n.dotCount, 10 + 16 + 16)   // "1", "0", "0"
        compare(n.pitch, Math.floor(n.pitch))
        compare(n.dotRadius, Math.round(n.pitch * 5 / 12))
        compare(n.pitch, 8)
        compare(n.dotRadius, 3)
        compare(make("16:32").num.dotRadius, 5)
    }

    function test_no_shrink_when_it_already_fits() {
        compare(make("16:32", 360).num.pitch, 12)
    }

    function test_accessible_name_is_the_value() {
        compare(make("16:32").num.Accessible.name, "16:32")
    }
}
