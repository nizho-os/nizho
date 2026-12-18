import QtQuick
import QtTest
import "../../desktop/plasma-dot-common"

TestCase {
    name: "DotMatrix"
    width: 400
    height: 200
    when: windowShown
    visible: true

    Component {
        id: stageC
        Item {
            property alias num: n
            property string value: "8"
            property real maxWidth: -1
            width: 320; height: 100
            Rectangle { anchors.fill: parent; color: "#ff00ff" }
            DotNumber { id: n; x: 10; y: 10; value: parent.value; fg: "#00ff00"; maxWidth: parent.maxWidth }
        }
    }

    function make(v, mw) {
        var s = createTemporaryObject(stageC, this, { value: v, maxWidth: mw === undefined ? -1 : mw })
        verify(s)
        return s
    }
    function near(a, b) { return Math.abs(a - b) <= 1 }
    function isColour(img, x, y, r, g, b) { return near(img.red(x, y), r) && near(img.green(x, y), g) && near(img.blue(x, y), b) }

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
        verify(isColour(img, 10 + 18, 10 + 6, 0, 255, 0), "dot centre")
        verify(isColour(img, 10 + 6, 10 + 6, 255, 0, 255), "unlit cell")
        verify(isColour(img, 10 + 12, 10 + 6, 255, 0, 255), "gap between two lit dots")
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
