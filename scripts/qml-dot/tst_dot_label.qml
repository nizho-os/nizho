import QtQuick
import QtTest
import "../qml/WidgetPx.js" as DotPx
import "../../desktop/plasma-dot-common"

TestCase {
    name: "DotLabel"
    width: 700
    height: 300
    when: windowShown
    visible: true

    readonly property string src: "../../desktop/plasma-dot-common/DotLabel.qml"

    function test_cell_size_is_whole_device_pixels() {
        compare(Dot.cellPx(2, 1), 2)
        compare(Dot.cellPx(2, 1.5), 2)
        compare(Dot.cellPx(1, 1.25), 0.8)
        compare(Dot.cellPx(1, 0.5), 2)
        for (var d = 1; d <= 3; d += 0.25)
            fuzzyCompare(Dot.cellPx(2, d) * d, Math.round(Dot.cellPx(2, d) * d), 0.0001, "dpr " + d)
    }

    Component {
        id: stageC
        Item {
            property alias label: l
            property string text: "POWER"
            property color color: "#00ff00"
            property real wrapWidth: -1
            property int maxLines: 0
            width: 400; height: 120
            Rectangle { anchors.fill: parent; color: "#ff00ff" }
            DotLabel { id: l; x: 8; y: 8; text: parent.text; color: parent.color
                       wrapMode: parent.wrapWidth > 0 ? Text.WordWrap : Text.NoWrap
                       maximumLineCount: parent.maxLines
                       elide: parent.maxLines > 0 ? Text.ElideRight : Text.ElideNone
                       width: parent.wrapWidth > 0 ? parent.wrapWidth : implicitWidth }
        }
    }
    function make(text, props) {
        var p = props || {}
        p.text = text
        var s = createTemporaryObject(stageC, this, p)
        verify(s)
        return s
    }

    function test_power_is_70_logical_pixels_wide_at_1x() {
        var l = make("POWER").label
        compare(l.implicitWidth, 5 * 7 * l.unit)
        compare(l.implicitHeight, 11 * l.unit)
        if (Screen.devicePixelRatio === 1)
            compare(l.implicitWidth, 70)
    }

    function test_lowercase_is_drawn_upper_case() {
        var a = make("power").label, b = make("POWER").label
        compare(a.runs.length, b.runs.length)
        verify(a.runs.length > 0)
    }

    // The expected 'P' (rows 3..10 of the 14-row box), as the font draws it.
    readonly property var expectP: [[1, 3, 4], [1, 4, 1], [5, 4, 1], [1, 5, 1], [5, 5, 1], [1, 6, 1], [5, 6, 1], [1, 7, 4], [1, 8, 1], [1, 9, 1], [1, 10, 1]]
    function test_P_has_the_expected_cells() {
        var l = make("P").label
        compare(JSON.stringify(l.runs), JSON.stringify(expectP))
    }

    function test_every_pixel_is_tile_colour_or_text_colour() {
        var s = make("POWER MODE")
        waitForRendering(s)
        var img = grabImage(s)
        var odd = 0, text = 0
        var k = Screen.devicePixelRatio    // device pixels per logical pixel; grabImage is cropped to the logical size
        var yEnd = Math.min(img.height, Math.round((8 + s.label.implicitHeight + 3 * s.label.unit) * k))
        var xEnd = Math.min(img.width, Math.round((8 + s.label.implicitWidth) * k))
        verify(xEnd >= Math.round((8 + s.label.implicitWidth) * k) - 1, "the whole label is inside the grabbed area")
        for (var y = Math.round(8 * k); y < yEnd; y++)
            for (var x = Math.round(8 * k); x < xEnd; x++) {
                var pix = DotPx.dev(img, x, y)
                var isText = DotPx.same(pix, "#00ff00")
                var isBack = DotPx.same(pix, "#ff00ff")
                if (isText) text++
                if (!isText && !isBack)
                    odd++
            }
        verify(text > 100, "some text pixels")
        compare(odd, 0, "pixels that are neither colour")
    }

    // Width, in logical pixels, of n characters.
    function chars(l, n) { return n * 7 * l.unit }

    function test_wrap_and_line_count() {
        var u = make("X").label.unit
        var l = make("HELLO WORLD AGAIN", { wrapWidth: 12 * 7 * u }).label   // 12 characters per line
        compare(l.maxChars, 12)
        compare(l.lines.length, 2)
        compare(l.lines[0].join(""), "HELLO WORLD")
        compare(l.implicitHeight, 2 * 11 * l.unit)
    }

    function test_elide_adds_an_ellipsis_and_respects_the_line_limit() {
        var u = make("X").label.unit
        var l = make("ABOUT 1 H 40 MIN LEFT AND SOME MORE", { wrapWidth: 11 * 7 * u, maxLines: 2 }).label
        compare(l.maxChars, 11)
        compare(l.lines.length, 2)
        compare(l.lines[1][l.lines[1].length - 1], "\u2026")
        verify(l.lines[1].length <= 11)
    }

    // First image row (device pixels) that holds a text pixel, scanning a label's box and its overflow.
    function firstTextRow(s, from) {
        var img = grabImage(s)
        var k = Screen.devicePixelRatio     // grabImage returns device pixels, cropped to the logical size
        for (var y = Math.round(from * k); y < img.height; y++)
            for (var x = Math.round(8 * k); x < Math.min(img.width, Math.round((8 + s.label.implicitWidth) * k)); x++)
                if (DotPx.same(DotPx.dev(img, x, y), "#00ff00"))
                    return y / k
        return -1
    }

    function test_the_line_box_is_eleven_cells_with_caps_three_px_below_its_top_at_1x() {
        var s = make("P")
        waitForRendering(s)
        var l = s.label
        compare(l.implicitHeight, 11 * l.unit)
        var top = firstTextRow(s, 0) - 8
        fuzzyCompare(top, 3 * l.unit + l.gridOffset, 0.0001, "top of P below the line top")
        if (Screen.devicePixelRatio === 1) {
            compare(l.implicitHeight, 22)
            compare(top, 3)
        }
        fuzzyCompare(l.gridOffset * Screen.devicePixelRatio, Math.round(l.gridOffset * Screen.devicePixelRatio), 0.0001)
    }

    function test_two_lines_are_one_line_box_apart() {
        var u = make("X").label.unit
        var s = make("P P", { wrapWidth: 7 * u })
        waitForRendering(s)
        compare(s.label.lines.length, 2)
        compare(s.label.implicitHeight, 2 * 11 * u)
        // Both lines draw a P: the second one's first run is one line box below the first's.
        var runs = s.label.runs, first = runs[0][1], second = -1
        for (var i = 0; i < runs.length; i++)
            if (runs[i][1] >= 11) { second = runs[i][1]; break }
        compare(second - first, 11)
    }

    function test_text_the_font_cannot_draw_uses_native_text() {
        var l = make("\u0ba4\u0bae\u0bbf\u0bb4\u0bcd").label
        verify(!l.supported)
        verify(l.implicitWidth > 0)
        compare(l.runs.length, 0)
        var s = make("\u0ba4\u0bae\u0bbf\u0bb4\u0bcd")
        waitForRendering(s)
        var img = grabImage(s)
        var lit = 0
        for (var y = 10; y < 10 + Math.min(40, s.label.implicitHeight); y++)
            for (var x = 10; x < 10 + Math.min(120, s.label.implicitWidth); x++)
                if (DotPx.dev(img, x, y).g > 100 && DotPx.dev(img, x, y).r < 160) lit++
        verify(lit > 10, "fallback text painted " + lit + " pixels")
    }

    function test_accessible_name_is_the_text() {
        compare(make("Power mode").label.Accessible.name, "Power mode")
    }
}
