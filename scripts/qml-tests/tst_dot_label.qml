import QtQuick
import QtTest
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
            DotLabel { id: l; x: 10; y: 10; text: parent.text; color: parent.color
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
        compare(l.implicitHeight, 14 * l.unit)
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
        var k = img.width / s.width        // device pixels per logical pixel
        for (var y = Math.round(10 * k); y < Math.round((10 + s.label.implicitHeight) * k); y++)
            for (var x = Math.round(10 * k); x < Math.round((10 + s.label.implicitWidth) * k); x++) {
                var isText = img.red(x, y) === 0 && img.green(x, y) === 255 && img.blue(x, y) === 0
                var isBack = img.red(x, y) === 255 && img.green(x, y) === 0 && img.blue(x, y) === 255
                if (isText) text++
                if (!isText && !isBack)
                    odd++
            }
        verify(text > 100, "some text pixels")
        compare(odd, 0, "pixels that are neither colour")
    }

    function test_wrap_and_line_count() {
        var l = make("HELLO WORLD AGAIN", { wrapWidth: 14 * 12 }).label    // 12 chars per line at unit 2
        if (l.unit !== 2) skip("unit is not 2 on this display")
        compare(l.lines.length, 2)
        compare(l.lines[0].join(""), "HELLO WORLD")
        compare(l.implicitHeight, 2 * 14 * l.unit)
    }

    function test_elide_adds_an_ellipsis_and_respects_the_line_limit() {
        var l = make("ABOUT 1 H 40 MIN LEFT AND SOME MORE", { wrapWidth: 11 * 14, maxLines: 2 }).label
        if (l.unit !== 2) skip("unit is not 2 on this display")
        compare(l.lines.length, 2)
        compare(l.lines[1][l.lines[1].length - 1], "\u2026")
        verify(l.lines[1].length <= 11)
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
                if (img.green(x, y) > 100 && img.red(x, y) < 160) lit++
        verify(lit > 10, "fallback text painted " + lit + " pixels")
    }

    function test_accessible_name_is_the_text() {
        compare(make("Power mode").label.Accessible.name, "Power mode")
    }
}
