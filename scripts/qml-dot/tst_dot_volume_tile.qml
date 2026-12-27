import QtQuick
import QtTest
import org.kde.kirigami as Kirigami
import "../qml/WidgetPx.js" as DotPx
import "../../desktop/plasma-dot-volume/contents/ui/text.js" as Volume
import "../../desktop/plasma-dot-common"

// The Dot volume tile (desktop/plasma-dot-volume/contents/ui/main.qml) rebuilt from the same shared pieces and the
// same text.js with fixed values: 40 %, muted, 150 % and no output. Run at every display scale by
// scripts/run-qml-tests.sh; each check is on whole device pixels.
TestCase {
    name: "DotVolumeTile"
    width: 900
    height: 500
    when: windowShown
    visible: true

    readonly property real m: 10
    function i18n(s) {
        var args = Array.prototype.slice.call(arguments, 1)
        return s.replace(/%(\d)/g, function (x, n) { return args[n - 1] })
    }

    Component {
        id: stageC
        Item {
            id: stage
            property bool darkMode: false
            property bool hasSink: true
            property bool muted: false
            property int pct: 40
            property alias tile: t
            property alias bar: b
            property alias num: num
            property alias cap: cap
            width: Math.ceil(212 * Screen.devicePixelRatio); height: Math.ceil(212 * Screen.devicePixelRatio)
            Kirigami.Theme.inherit: false
            Kirigami.Theme.colorSet: Kirigami.Theme.Window
            Kirigami.Theme.backgroundColor: darkMode ? "#1b1b1b" : "#fafafa"
            Kirigami.Theme.highlightColor: "#3daee9"
            Rectangle { anchors.fill: parent; color: "#ff00ff" }
            DotFrame {
                x: 10; y: 10
                width: 192; height: 192
                DotTile {
                    id: t
                    anchors.fill: parent
                    kind: "w"
                    interactive: stage.hasSink
                    readonly property var rows: Dot.cardRows(num.implicitHeight, Screen.devicePixelRatio)
                    DotLabel { id: cap; x: Dot.padding; y: Dot.snap(Dot.capY, Screen.devicePixelRatio); width: parent.width - Dot.padding * 2; text: Volume.caption(stage.hasSink, stage.muted, i18n); color: t.sub }
                    DotNumberFit {
                        id: num
                        x: Dot.padding; y: t.rows.numY
                        value: Volume.number(stage.hasSink, stage.pct)
                        narrowOne: stage.hasSink && stage.pct >= 100
                        showUnlit: !stage.hasSink
                        dim: t.dim
                        maxWidth: Math.min(parent.width - Dot.padding * 2, columns * 12)
                        fg: t.fg
                    }
                    DotBar {
                        id: b
                        x: Dot.padding; y: t.rows.footY
                        count: Volume.dots
                        on: Volume.lit(stage.pct, stage.muted, Volume.dots)
                        fg: t.fg; dim: t.dim
                    }
                }
            }
        }
    }

    function stage(dark, props) {
        var p = props || {}
        p.darkMode = dark
        var s = createTemporaryObject(stageC, this, p)
        verify(s)
        waitForRendering(s)
        return s
    }
    function count(img, x, y, w, h, c) {
        var d = Screen.devicePixelRatio, n = 0
        for (var Y = Math.round(y * d); Y < Math.min(img.height, Math.round((y + h) * d)); Y++)
            for (var X = Math.round(x * d); X < Math.min(img.width, Math.round((x + w) * d)); X++)
                if (DotPx.same(DotPx.dev(img, X, Y), c))
                    n++
        return n
    }
    function dotColour(img, s, i) {
        return DotPx.px(img, m + s.bar.x + i * 12 + 4, m + s.bar.y + 4, Screen.devicePixelRatio)
    }

    function check(dark) {
        var s = stage(dark), d = Screen.devicePixelRatio, tag = dark ? "dark" : "light"
        var img = grabImage(s)
        var bg = dark ? "#161616" : "#FFFFFF"
        compare(String(s.tile.bg).toUpperCase(), bg, tag + " tile colour")
        verify(DotPx.same(DotPx.px(img, m + 170, m + 100, d), bg), tag + " body")
        // 40 %: the wall's size, pitch 12 on a 132 px number; four lit dots, six unlit.
        compare(s.num.pitchDevice, Math.round(12 * d), tag + " pitch is the wall's 12")
        fuzzyCompare(s.num.implicitWidth, 132, 0.0001)
        compare(s.num.implicitHeight, 84)
        for (var i = 0; i < 10; i++)
            verify(DotPx.same(dotColour(img, s, i), i < 4 ? s.tile.fg : s.tile.dim), tag + " bar dot " + i)
        compare(s.bar.width, 116)
        fuzzyCompare(s.bar.y, Dot.snap(158, d), 0.0001)
        verify(count(img, m + s.num.x, m + s.num.y, s.num.implicitWidth, s.num.implicitHeight, s.tile.fg) > 100, tag + " number is drawn")
        compare(s.cap.text, "VOLUME")
        verify(count(img, m + s.cap.x, m + s.cap.y, s.cap.implicitWidth, s.cap.implicitHeight + 6, s.tile.sub) > 60, tag + " caption")
    }
    function test_light() { check(false) }
    function test_dark() { check(true) }

    function test_150_percent_fits_the_column_on_whole_device_pixels() {
        var s = stage(false, { pct: 150 }), d = Screen.devicePixelRatio
        compare(s.num.value, "150")
        verify(s.num.implicitWidth <= 152 + 0.0001, "width " + s.num.implicitWidth)
        verify(s.num.implicitWidth > 120, "not shrunk to nothing: " + s.num.implicitWidth)
        verify(s.num.pitchDevice < Math.round(12 * d))
        fuzzyCompare(s.num.y * d, Math.round(s.num.y * d), 0.0001)
        // The whole bar is lit above 100 %.
        var img = grabImage(s)
        for (var i = 0; i < 10; i++)
            verify(DotPx.same(dotColour(img, s, i), s.tile.fg), "dot " + i)
        verify(s.bar.y > s.num.y + s.num.implicitHeight, "bar below the number")
        // The right edge of the number stays inside the tile's padding.
        verify(s.num.x + s.num.implicitWidth <= 192 - Dot.padding + 0.0001)
    }

    function test_muted_says_so_in_the_caption_and_the_bar_is_dim() {
        var s = stage(false, { muted: true }), d = Screen.devicePixelRatio
        var img = grabImage(s)
        compare(s.cap.text, "MUTED")
        compare(s.num.value, "40")
        for (var i = 0; i < 10; i++)
            verify(DotPx.same(dotColour(img, s, i), s.tile.dim), "dim dot " + i)
        verify(count(img, m + s.cap.x, m + s.cap.y, s.cap.implicitWidth, s.cap.implicitHeight + 6, s.tile.sub) > 40)
        verify(d > 0)
    }

    function test_no_output_shows_dashes_on_an_unlit_matrix_and_ten_unlit_dots_and_is_not_a_tab_stop() {
        var s = stage(false, { hasSink: false, pct: 0 })
        var img = grabImage(s)
        compare(s.cap.text, "NO OUTPUT")
        compare(s.num.value, "--")
        verify(s.bar.visible)
        compare(s.bar.lit, 0)
        verify(!s.tile.interactive)
        // The dashes are the only lit cells; the rest of the 5 x 7 matrices are in the bar's unlit colour.
        compare(s.num.dots.filter(function (x) { return x.c === "fg" }).length, 10)
        compare(s.num.dots.filter(function (x) { return x.c === "dim" }).length, 2 * 35 - 10)
        verify(count(img, m + 20, m + s.bar.y - 2, 116, 12, s.tile.dim) > 100, "ten unlit dots")
        verify(s.cap.lines.length === 1)
    }
    function test_from_100_percent_the_leading_one_is_three_columns_and_three_digits_fit() {
        for (var p = 100; p <= 150; p += 25) {
            var s = stage(false, { pct: p })
            compare(s.num.columns, 15, p + " is 3 + 1 + 5 + 1 + 5 columns")
            verify(s.num.implicitWidth <= 152 + 0.0001, p + " width " + s.num.implicitWidth)
            compare(s.num.pitchDevice, Math.floor(152 * Screen.devicePixelRatio / 15 + 0.000001))
        }
        var t = stage(false, { pct: 40 })
        compare(t.num.columns, 11, "two digits keep the five-column glyphs")
        compare(stage(false, { pct: 99 }).num.columns, 11)
    }

    function test_the_focus_ring_shows_on_the_tile_only_while_there_is_an_output() {
        var s = stage(false), d = Screen.devicePixelRatio
        s.tile.forceActiveFocus()
        waitForRendering(s)
        verify(s.tile.activeFocus)
        verify(DotPx.same(DotPx.px(grabImage(s), m + 4, m + 96, d), "#C2410C"), "ring inside the left edge")
    }
}
