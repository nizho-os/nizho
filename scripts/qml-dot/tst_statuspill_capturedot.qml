import QtQuick
import QtTest
import org.kde.kirigami as Kirigami
import "../qml/WidgetPx.js" as DotPx
import "../../desktop/plasma-statuspill/contents/ui"

// The top-bar capture mark: an 8 px dot in the Nizho style, the kind's pixel icon in the Dot style.
TestCase {
    id: testCase
    name: "StatuspillCaptureDot"
    width: 400
    height: 200
    when: windowShown
    visible: true

    Component {
        id: stageC
        Item {
            id: stage
            property bool iconMode: false
            property string kind: "camera"
            property bool lightBar: false
            property alias dot: dot
            width: Math.ceil(80 * Screen.devicePixelRatio); height: Math.ceil(60 * Screen.devicePixelRatio)
            Kirigami.Theme.inherit: false
            Kirigami.Theme.textColor: lightBar ? "#111111" : "#f2f2f0"
            Rectangle { anchors.fill: parent; color: "#ff00ff" }
            CaptureDot { id: dot; x: 10; y: 10; iconTarget: 16; kind: stage.kind; iconMode: stage.iconMode; shown: false; held: true; opacity: 1 }   // resting: no fade
        }
    }
    function stage(props) {
        var s = createTemporaryObject(stageC, this, props)
        verify(s); waitForRendering(s)
        return s
    }
    function count(img, x, y, w, h, c) {
        var d = Screen.devicePixelRatio, n = 0
        for (var Y = Math.round(y * d); Y < Math.min(img.height, Math.round((y + h) * d)); Y++)
            for (var X = Math.round(x * d); X < Math.min(img.width, Math.round((x + w) * d)); X++)
                if (DotPx.same(DotPx.dev(img, X, Y), c)) n++
        return n
    }

    function test_the_nizho_style_keeps_the_8_px_dot() {
        var s = stage({ iconMode: false })
        compare(s.dot.width, 8); compare(s.dot.height, 8); compare(s.dot.radius, 4)
        compare(String(s.dot.color).toLowerCase(), "#3fbf7f")
    }
    function check_icon(kind, lightBar, want) {
        var s = stage({ iconMode: true, kind: kind, lightBar: lightBar })
        compare(String(s.dot.color), "#00000000")
        var d = Screen.devicePixelRatio
        // No bigger than the bar's 16 px status icons, in whole device pixels. At 1x one glyph cell is already 1 px
        // (18 to 20 px tall), the smallest this font of 20-cell icons can be drawn crisply.
        var limit = d >= 1.2 ? 16 : 20
        verify(s.dot.height <= limit + 0.001 && s.dot.width <= limit + 0.001, kind + " size " + s.dot.width + "x" + s.dot.height + " at " + d)
        verify(s.dot.height > 8, kind + " is an icon")
        verify(Math.abs(s.dot.height * d - Math.round(s.dot.height * d)) < 0.001, "whole device pixels")
        var img = grabImage(s)
        var n = count(img, 10, 10, s.dot.width, s.dot.height, want)
        verify(n > 20, kind + " icon colour " + want + " n=" + n)
        // Cropped to the lit cells: the stage beside the icon is still magenta.
        verify(count(img, 10 + s.dot.width + 1, 10, 6, s.dot.height, "#FF00FF") > 0)
    }
    function test_dot_camera_dark() { check_icon("camera", false, "#3FBF7F") }
    function test_dot_camera_light() { check_icon("camera", true, "#17714A") }
    function test_dot_microphone_dark() { check_icon("microphone", false, "#F0A63A") }
    function test_dot_microphone_light() { check_icon("microphone", true, "#8F5300") }
    function test_dot_screen_dark() { check_icon("screen", false, "#4F8FE0") }
    function test_dot_screen_light() { check_icon("screen", true, "#2C5FB3") }
}
