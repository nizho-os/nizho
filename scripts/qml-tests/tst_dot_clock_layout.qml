import QtQuick
import QtTest
import org.kde.kirigami as Kirigami
import "../../desktop/plasma-dot-common"

// The Dot clock's layout (desktop/plasma-dotclock/contents/ui/main.qml) rebuilt from the same shared pieces.
TestCase {
    name: "DotClockLayout"
    width: 900
    height: 500
    when: windowShown
    visible: true

    Component {
        id: stageC
        Item {
            property bool darkMode: false
            property alias tile: t
            property alias cap: capL
            property alias num: n
            property alias foot: footL
            // grabImage returns device pixels cropped to the item's logical size, so the grabbed item is made
            // dpr times larger than the 400 x 192 tile to hold all of it.
            width: Math.ceil(400 * Screen.devicePixelRatio); height: Math.ceil(192 * Screen.devicePixelRatio)
            Kirigami.Theme.inherit: false
            Kirigami.Theme.colorSet: Kirigami.Theme.Window
            Kirigami.Theme.backgroundColor: darkMode ? "#1b1b1b" : "#fafafa"
            Rectangle { anchors.fill: parent; color: "#ff00ff" }
            DotFrame {
                cols: 2; rows: 1
                width: 400; height: 192
                DotTile {
                    id: t
                    anchors.fill: parent
                    kind: "w"
                    DotLabel { id: capL; x: Dot.padding; y: Dot.snap(Dot.capY, Screen.devicePixelRatio); text: "Kolkata PM"; color: t.fg
                               elide: Text.ElideRight; width: parent.width - Dot.padding * 2 }
                    DotNumber { id: n; x: Dot.padding; y: Dot.snap(Dot.numY, Screen.devicePixelRatio); value: "16:32"; fg: t.fg
                                maxWidth: parent.width - Dot.padding * 2 }
                    DotLabel { id: footL; x: Dot.padding; y: Dot.snap(Dot.footY, Screen.devicePixelRatio); text: "Thu 17 Dec"; color: t.fg }
                }
            }
        }
    }

    function stage(dark) {
        var s = createTemporaryObject(stageC, this, { darkMode: dark })
        verify(s)
        waitForRendering(s)
        return s
    }

    function test_the_number_is_300_by_84_and_left_aligned_at_the_wall_row() {
        var s = stage(false)
        compare(s.num.implicitWidth, 300)
        compare(s.num.implicitHeight, 84)
        compare(s.num.x, 20)
        fuzzyCompare(s.num.y, Dot.snap(58, Screen.devicePixelRatio), 0.0001)
        compare(s.tile.width, 400)
        compare(s.tile.height, 192)
    }

    function test_the_first_dot_centre_of_1632_is_at_50_64() {
        var s = stage(false)
        var first = s.num.plan.cells[0]               // the top of the "1"
        compare(first.x, 2)
        compare(first.y, 0)
        var cx = s.num.x + first.x * s.num.pitch + s.num.pitch / 2
        var cy = s.num.y + first.y * s.num.pitch + s.num.pitch / 2
        if (Screen.devicePixelRatio === 1) {
            compare(cx, 50)
            compare(cy, 64)
        }
    }

    function test_rows_sit_on_the_wall_and_on_whole_device_pixels() {
        var s = stage(false), d = Screen.devicePixelRatio
        var ys = [s.cap.y, s.num.y, s.foot.y]
        for (var i = 0; i < ys.length; i++)
            fuzzyCompare(ys[i] * d, Math.round(ys[i] * d), 0.0001, "row " + i)
        fuzzyCompare(s.cap.y, Dot.snap(20, d), 0.0001)
        fuzzyCompare(s.foot.y, Dot.snap(158, d), 0.0001)
    }

    // Only the tile colour and the text colour appear in a label's box (grabImage is device pixels, cropped to
    // the logical size, so the stage is made to fit: see the scale note in tst_dot_label.qml).
    function onlyTwoColours(s, label, dark) {
        var d = Screen.devicePixelRatio
        var img = grabImage(s)
        var bg = s.tile.bg, fg = s.tile.fg
        function is(x, y, c) { return Math.abs(img.red(x, y) - c.r * 255) <= 1 && Math.abs(img.green(x, y) - c.g * 255) <= 1 && Math.abs(img.blue(x, y) - c.b * 255) <= 1 }
        var x0 = Math.round(label.x * d), x1 = Math.min(img.width, Math.round((label.x + label.implicitWidth) * d))
        var y0 = Math.round(label.y * d), y1 = Math.min(img.height, Math.round((label.y + label.implicitHeight + 3 * label.unit) * d))
        var odd = 0, text = 0
        for (var y = y0; y < y1; y++)
            for (var x = x0; x < x1; x++) {
                if (is(x, y, fg)) text++
                else if (!is(x, y, bg)) odd++
            }
        verify(text > 50, "text pixels")
        return odd
    }

    function test_caption_and_foot_boxes_hold_only_tile_and_text_colours() {
        for (var m = 0; m < 2; m++) {
            var s = stage(m === 1)
            compare(onlyTwoColours(s, s.cap, m === 1), 0, "caption, dark " + m)
            compare(onlyTwoColours(s, s.foot, m === 1), 0, "foot, dark " + m)
        }
    }
}
