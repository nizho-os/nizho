import QtQuick
import QtTest
import org.kde.kirigami as Kirigami
import "../qml/WidgetPx.js" as DotPx
import "../../desktop/plasma-dot-analogclock/contents/ui/face.js" as Face
import "../../desktop/plasma-dot-common"

// The analog clock as the approved still shows it (analog-e2.png): a square tile with the stepped corners, white
// in Light and #161616 in Dark (analog-e2.py PAL), the face centred in it, at the 1x1 and the 2x2 size. The
// stage repeats the composition of the widget's main.qml.
TestCase {
    name: "DotClockTile"
    width: 900
    height: 500
    when: windowShown
    visible: true

    readonly property color backdrop: "#ff00ff"

    Component {
        id: stageC
        Item {
            id: stage
            property bool darkMode: false
            property bool large: false
            property alias tile: t
            readonly property int side: large ? 400 : 192
            width: DotPx.stage(side + 8, Screen.devicePixelRatio); height: DotPx.stage(side + 8, Screen.devicePixelRatio)
            Kirigami.Theme.inherit: false
            Kirigami.Theme.colorSet: Kirigami.Theme.Window
            Kirigami.Theme.backgroundColor: darkMode ? "#1b1b1b" : "#fafafa"
            Rectangle { anchors.fill: parent; color: "#ff00ff" }
            DotTile {
                id: t
                x: 4; y: 4; width: stage.side; height: stage.side
                kind: "w"
                readonly property int faceSize: stage.large ? 360 : 152
                DotCells {
                    x: Dot.snap((t.width - t.faceSize) / 2, Screen.devicePixelRatio)
                    y: Dot.snap((t.height - t.faceSize) / 2, Screen.devicePixelRatio)
                    width: t.faceSize
                    height: t.faceSize
                    dots: Face.dots(t.faceSize, 4, 32)
                    colors: ({ fg: t.fg, sub: t.sub, tick: Dot.tick(t.dark) })
                }
            }
        }
    }

    function is(img, x, y, c, what) {
        var p = DotPx.px(img, x, y, Screen.devicePixelRatio)
        verify(DotPx.same(p, c), what + ": got " + DotPx.text(p))
    }

    function check(dark, large) {
        var s = createTemporaryObject(stageC, this, { darkMode: dark, large: large })
        verify(s)
        compare(s.tile.dark, dark)
        waitForRendering(s)
        var img = grabImage(s), side = s.side, tag = (dark ? "dark " : "light ") + (large ? "2x2" : "1x1")
        var want = dark ? "#161616" : "#FFFFFF"
        compare(String(s.tile.bg).toUpperCase(), want, tag + " tile colour")
        // The stepped corner: the very corner and the diagonal step are backdrop, the pixel past the notch is the tile.
        var o = 4, e = side - 1
        is(img, o, o, backdrop, tag + " top-left corner")
        is(img, o + 3, o + 3, backdrop, tag + " top-left step")
        is(img, o + e, o, backdrop, tag + " top-right corner")
        is(img, o, o + e, backdrop, tag + " bottom-left corner")
        is(img, o + e, o + e, backdrop, tag + " bottom-right corner")
        is(img, o + 4, o, want, tag + " past the notch, top")
        is(img, o, o + 4, want, tag + " past the notch, left")
        is(img, o + 8, o + 100, want, tag + " body, away from the face")
        // The face is centred: the four main marks (12, 3, 6, 9) sit the same distance from the tile centre.
        var c = side / 2, k = s.tile.faceSize / 152, r = 70 * k
        var fg = s.tile.fg
        is(img, o + c, o + c - r, fg, tag + " mark 12")
        is(img, o + c, o + c + r, fg, tag + " mark 6")
        is(img, o + c - r, o + c, fg, tag + " mark 9")
        is(img, o + c + r, o + c, fg, tag + " mark 3")
        // A minute tick, in the tick colour of the mode.
        var tickAt = DotPx.px(img, o + c + 70 * k * Math.sin(6 * Math.PI / 180), o + c - 70 * k * Math.cos(6 * Math.PI / 180), Screen.devicePixelRatio)
        verify(DotPx.same(tickAt, dark ? "#6A6A6A" : "#949494"), tag + " tick colour, got " + DotPx.text(tickAt))
    }

    function test_light_1x1() { check(false, false) }
    function test_dark_1x1() { check(true, false) }
    function test_light_2x2() { check(false, true) }
    function test_dark_2x2() { check(true, true) }
}
