import QtQuick
import QtTest
import org.kde.kirigami as Kirigami
import "../qml/WidgetPx.js" as DotPx
import "../../desktop/plasma-dot-brightness/contents/ui/text.js" as Bright
import "../../desktop/plasma-dot-common"

// The Dot brightness tile (desktop/plasma-dot-brightness/contents/ui/main.qml) rebuilt from the same shared pieces and
// the same text.js with a fixed display: the built-in screen at 64 %, and a second stage with no adjustable display.
// Run at every display scale by scripts/run-qml-tests.sh; each check is on whole device pixels.
TestCase {
    name: "DotBrightnessTile"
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
            property var display: ({ name: "display0", label: "Built-in Screen", isInternal: true, brightness: 6400, max: 10000 })
            property bool canAdjust: true
            property alias tile: t
            property alias bar: b
            property alias icon: ic
            property alias cap: cap
            property alias foot: foot
            width: Math.ceil(420 * Screen.devicePixelRatio); height: Math.ceil(212 * Screen.devicePixelRatio)
            Kirigami.Theme.inherit: false
            Kirigami.Theme.colorSet: Kirigami.Theme.Window
            Kirigami.Theme.backgroundColor: darkMode ? "#1b1b1b" : "#fafafa"
            Kirigami.Theme.highlightColor: "#3daee9"
            Rectangle { anchors.fill: parent; color: "#ff00ff" }
            DotFrame {
                x: 10; y: 10
                cols: 2; rows: 1
                width: 400; height: 192
                DotTile {
                    id: t
                    anchors.fill: parent
                    kind: "w"
                    interactive: stage.canAdjust
                    readonly property var rows: Dot.cardRows(48, Screen.devicePixelRatio)
                    DotLabel { id: cap; x: Dot.padding; y: Dot.snap(Dot.capY, Screen.devicePixelRatio); text: "BRIGHTNESS"; color: t.sub }
                    DotIcon { id: ic; x: Dot.padding; y: t.rows.numY; name: "sun"; fg: stage.canAdjust ? t.fg : t.sub }
                    DotBar {
                        id: b
                        x: Dot.padding + 48 + 20
                        y: t.rows.numY + Dot.snap((48 - implicitHeight) / 2, Screen.devicePixelRatio)
                        count: Bright.dots
                        on: stage.canAdjust ? Bright.lit(Bright.percent(stage.display), Bright.dots) : 0
                        fg: t.fg; dim: t.dim
                    }
                    DotLabel {
                        id: foot
                        x: Dot.padding; y: t.rows.footY
                        width: parent.width - Dot.padding * 2
                        text: stage.canAdjust ? Bright.foot(stage.display, i18n) : Bright.unavailable(i18n)
                        color: t.sub; elide: Text.ElideRight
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

    // Device pixels of colour c in a logical rectangle of the stage.
    function count(img, x, y, w, h, c) {
        var d = Screen.devicePixelRatio, n = 0
        for (var Y = Math.round(y * d); Y < Math.min(img.height, Math.round((y + h) * d)); Y++)
            for (var X = Math.round(x * d); X < Math.min(img.width, Math.round((x + w) * d)); X++)
                if (DotPx.same(DotPx.dev(img, X, Y), c))
                    n++
        return n
    }
    function dotCentre(s, i) { return { x: m + s.bar.x + i * 12 + 4, y: m + s.bar.y + 4 } }

    function check(dark) {
        var s = stage(dark), d = Screen.devicePixelRatio, tag = dark ? "dark" : "light"
        var img = grabImage(s)
        var bg = dark ? "#161616" : "#FFFFFF"
        compare(String(s.tile.bg).toUpperCase(), bg, tag + " tile colour")
        verify(DotPx.same(DotPx.px(img, m + 300, m + 40, d), bg), tag + " body")
        verify(DotPx.same(DotPx.px(img, m, m, d), "#ff00ff"), tag + " stepped corner is cut")
        // 64 % of 24 dots: 15 lit in the text colour, 9 unlit in the dim colour, nothing else on the bar's row.
        compare(s.bar.lit, 15)
        for (var i = 0; i < 24; i++) {
            var c = dotCentre(s, i)
            verify(DotPx.same(DotPx.px(img, c.x, c.y, d), i < 15 ? s.tile.fg : s.tile.dim), tag + " dot " + i)
        }
        // The row fits the tile's padding: icon 48, gap 20, bar 284 = 352 of the 360 px of content.
        verify(s.bar.x + s.bar.implicitWidth <= 400 - Dot.padding + 0.0001, "bar right edge " + (s.bar.x + s.bar.implicitWidth))
        // The sun is drawn in the text colour, the bar's dots are vertically centred on it.
        verify(count(img, m + s.icon.x, m + s.icon.y, 48, 48, s.tile.fg) > 40, tag + " sun is drawn")
        fuzzyCompare(s.bar.y + 4, s.icon.y + 24, 1 / d + 0.0001)
        // Caption and the percentage are in the caption colour, on whole device pixels.
        verify(count(img, m + s.cap.x, m + s.cap.y, s.cap.implicitWidth, s.cap.implicitHeight + 6, s.tile.sub) > 100, tag + " caption")
        verify(count(img, m + s.foot.x, m + s.foot.y, s.foot.implicitWidth, s.foot.implicitHeight + 6, s.tile.sub) > 20, tag + " 64%")
        compare(s.foot.text, "64%")
        fuzzyCompare(s.foot.y * d, Math.round(s.foot.y * d), 0.0001)
        fuzzyCompare(s.bar.y * d, Math.round(s.bar.y * d), 0.0001)
        verify(s.foot.y > s.bar.y + s.bar.height, tag + " foot below the bar")
        // Text and marks are readable against the tile.
        verify(DotPx.same(DotPx.px(img, m + 10, m + 96, d), bg))
    }
    function test_light() { check(false) }
    function test_dark() { check(true) }

    function test_without_an_adjustable_display_the_rows_stay_the_sun_is_grey_and_no_dot_is_lit() {
        var s = stage(false, { canAdjust: false })
        var img = grabImage(s), d = Screen.devicePixelRatio
        verify(s.bar.visible && s.icon.visible && s.foot.visible)
        compare(s.foot.text, "NOT ADJUSTABLE HERE")
        verify(s.foot.lines.length === 1, "one line: " + s.foot.lines.length)
        compare(String(s.icon.fg).toUpperCase(), String(s.tile.sub).toUpperCase())
        compare(s.bar.lit, 0)
        verify(count(img, m + s.foot.x, m + s.foot.y, s.foot.implicitWidth, s.foot.implicitHeight + 6, s.tile.sub) > 60, "words are drawn")
        // 24 unlit dots in the bar's own unlit colour; none in the text colour.
        verify(count(img, m + 88, m + s.bar.y - 2, 284, 12, s.tile.dim) > 100)
        compare(count(img, m + 88, m + s.bar.y - 2, 284, 12, s.tile.fg), 0)
        // The same rows as an adjustable screen: the sun and the bar sit where they do there.
        var a = stage(false)
        compare(s.bar.y, a.bar.y)
        compare(s.icon.y, a.icon.y)
        compare(s.foot.y, a.foot.y)
        verify(!s.tile.interactive)
        verify(s.tile.width > 0 && d > 0)
    }

    function test_the_focus_ring_shows_on_an_adjustable_tile_only() {
        var s = stage(false), d = Screen.devicePixelRatio
        s.tile.forceActiveFocus()
        waitForRendering(s)
        var img = grabImage(s)
        verify(s.tile.activeFocus)
        // The ring is 2 px inside the tile edge, one step in from it, in the mark's small-mark colour.
        verify(DotPx.same(DotPx.px(img, m + 4, m + 96, d), "#C2410C"), "ring inside the left edge")
        verify(DotPx.same(DotPx.px(img, m - 1, m + 96, d), "#ff00ff"), "nothing outside the tile")
        s.tile.focus = false
        s.canAdjust = false
        waitForRendering(s)
        img = grabImage(s)
        verify(!DotPx.same(DotPx.px(img, m + 4, m + 96, d), "#C2410C"), "no ring on a tile that cannot act")
    }

    function test_a_display_that_is_not_built_in_is_named_under_the_bar() {
        var s = stage(false, { display: { name: "display1", label: "Dell U2720Q", isInternal: false, brightness: 30, max: 100 } })
        compare(s.foot.text, "30% \u00b7 Dell U2720Q")
        compare(s.bar.lit, 7)
        verify(s.foot.lines.length === 1)
    }
}
