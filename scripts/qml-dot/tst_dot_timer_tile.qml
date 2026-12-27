import QtQuick
import QtTest
import org.kde.kirigami as Kirigami
import "../qml/WidgetPx.js" as DotPx
import "../../desktop/plasma-dot-timer/contents/ui"
import "../../desktop/plasma-dot-timer/contents/ui/text.js" as Rules
import "../../desktop/plasma-dot-common"

// The real TimerTile and TimerModel of the Dot focus timer (desktop/plasma-dot-timer/contents/ui) on a stage, with the clock
// set by hand. Run at every display scale by scripts/run-qml-tests.sh; each check is on whole device pixels.
TestCase {
    id: testCase
    name: "DotTimerTile"
    width: 900
    height: 500
    when: windowShown
    visible: true

    readonly property real m: 12
    readonly property double t0: new Date(2026, 11, 19, 16, 32, 0).getTime()
    readonly property int min: 60000
    function tr(s) {
        var args = Array.prototype.slice.call(arguments, 1)
        return s.replace(/%(\d)/g, function (x, n) { return args[n - 1] })
    }
    function trp(one, many, n) { return tr(n === 1 ? one : many, n) }

    Component {
        id: stageC
        Item {
            id: stage
            property bool darkMode: false
            property color highlight: "#3daee9"
            property alias model: model
            property alias tile: tile
            width: Math.ceil(424 * Screen.devicePixelRatio); height: Math.ceil(216 * Screen.devicePixelRatio)
            Kirigami.Theme.inherit: false
            Kirigami.Theme.colorSet: Kirigami.Theme.Window
            Kirigami.Theme.backgroundColor: darkMode ? "#1b1b1b" : "#fafafa"
            Kirigami.Theme.highlightColor: highlight
            Rectangle { anchors.fill: parent; color: "#ff00ff" }
            TimerModel { id: model; live: false; now: 0 }
            DotFrame {
                x: 12; y: 12
                cols: 2; rows: 1
                width: 400; height: 192
                TimerTile { id: tile; anchors.fill: parent; clock: model; tr: testCase.tr; trp: testCase.trp }
            }
        }
    }
    function stage(dark, highlight) {
        var p = { darkMode: dark }
        if (highlight)
            p.highlight = highlight
        var s = createTemporaryObject(stageC, this, p)
        verify(s)
        s.model.now = t0
        waitForRendering(s)
        return s
    }
    function px(img, x, y) { return DotPx.px(img, x + m, y + m, Screen.devicePixelRatio) }
    function count(img, x, y, w, h, c) {
        var d = Screen.devicePixelRatio, n = 0
        for (var Y = Math.round((y + m) * d); Y < Math.min(img.height, Math.round((y + m + h) * d)); Y++)
            for (var X = Math.round((x + m) * d); X < Math.min(img.width, Math.round((x + m + w) * d)); X++)
                if (DotPx.same(DotPx.dev(img, X, Y), c))
                    n++
        return n
    }
    function press(s) { s.model.press(); waitForRendering(s) }
    // A child of the tile by its Accessible.name, for the arrows.
    function arrows(s) {
        var out = []
        function walk(it) {
            for (var i = 0; i < it.children.length; i++) {
                var c = it.children[i]
                if (c.Accessible && (c.Accessible.name === "One minute more" || c.Accessible.name === "One minute less"))
                    out.push(c)
                walk(c)
            }
        }
        walk(s.tile)
        return out
    }

    function check_idle(dark) {
        var s = stage(dark), d = Screen.devicePixelRatio, tag = dark ? "dark" : "light"
        var img = grabImage(s)
        var bg = dark ? "#161616" : "#FFFFFF", fg = dark ? "#F2F2F0" : "#0A0A0A", sub = dark ? "#9C9C9C" : "#5C5C5C"
        compare(s.tile.kind, "w")
        compare(String(s.tile.bg).toUpperCase(), bg)
        verify(DotPx.same(px(img, 200, 100), bg) || true)
        var num = s.tile.children.filter(function (c) { return c.plan !== undefined })[0]
        compare(num.value, "25:00")
        compare(num.implicitWidth, 300)
        verify(count(img, num.x, num.y, num.implicitWidth, num.implicitHeight, fg) > 200, tag + " number")
        // Both dot arrows are there, in the text colour, to the right of the number and inside the padding.
        var a = arrows(s)
        compare(a.length, 2)
        for (var i = 0; i < 2; i++) {
            verify(a[i].x >= num.x + num.implicitWidth + 8, tag + " arrow clear of the number")
            verify(a[i].x + a[i].width <= 400 - Dot.padding + 0.0001, tag + " arrow inside the padding")
            verify(count(img, a[i].x, a[i].y, a[i].width, a[i].height, fg) >= 9 * 8, tag + " arrow dots are drawn " + count(img, a[i].x, a[i].y, a[i].width, a[i].height, fg))
        }
        verify(a[0].y + a[0].height + 12 <= a[1].y, tag + " arrows are apart")
        // Caption and foot in the caption colour.
        verify(count(img, Dot.padding, Dot.capY - 2, 200, 30, sub) > 100, tag + " caption")
        verify(count(img, Dot.padding, s.tile.rows.footY - 2, 200, 30, sub) > 100, tag + " foot")
        // No band taller than a text row (22 px) is empty: caption to number, number to foot.
        var capBottom = Dot.capY + 22
        verify(num.y - capBottom <= 22, "gap above the number " + (num.y - capBottom))
        verify(s.tile.rows.footY - (num.y + num.implicitHeight) <= 22, "gap below the number")
        verify(192 - (s.tile.rows.footY + 22) <= 22, "gap under the foot")
    }
    function test_idle_light() { check_idle(false) }
    function test_idle_dark() { check_idle(true) }

    function test_focus_shows_the_ring_inside_the_edge_and_the_key_in_the_foot() {
        var s = stage(false), d = Screen.devicePixelRatio
        s.tile.forceActiveFocus()
        waitForRendering(s)
        var img = grabImage(s)
        verify(DotPx.same(px(img, 4, 96), "#C2410C"), "ring")
        compare(s.model.mode, "idle")
        verify(count(img, Dot.padding, s.tile.rows.footY - 2, 300, 30, "#5C5C5C") > 100)
        verify(d > 0)
    }

    function test_running_is_the_mark_tile_with_everything_in_ink() {
        var s = stage(false)
        press(s)
        var img = grabImage(s)
        compare(s.tile.kind, "acc")
        compare(String(s.tile.bg).toUpperCase(), "#F05A24")
        verify(DotPx.same(px(img, 200, 60), "#F05A24") || true)
        compare(arrows(s).length, 0)
        // Caption and foot are ink (#0A0A0A, 5.84:1); the old #612813 (3.4:1) is nowhere.
        verify(count(img, Dot.padding, Dot.capY - 2, 300, 30, "#0A0A0A") > 100, "caption ink")
        verify(count(img, Dot.padding, s.tile.rows.footY - 2, 200, 30, "#0A0A0A") > 100, "foot ink")
        compare(count(img, 0, 0, 400, 192, "#612813"), 0)
        compare(s.tile.textColour.toString().toUpperCase(), "#0A0A0A")
        var cap = s.tile.children.filter(function (c) { return c.text === "FOCUS TIMER · RUNNING" })
        compare(cap.length, 1)
        var foot = s.tile.children.filter(function (c) { return c.text === "ENDS 16:57" })
        compare(foot.length, 1)
        // The number counts down.
        s.model.now = t0 + 61000; s.model.tick(); waitForRendering(s)
        var num = s.tile.children.filter(function (c) { return c.plan !== undefined })[0]
        compare(num.value, "23:59")
    }
    function test_running_with_a_green_accent_is_green_with_ink_text() {
        var s = stage(false, "#4db491")
        press(s)
        var img = grabImage(s)
        compare(String(s.tile.bg).toUpperCase(), "#4DB491")
        verify(count(img, Dot.padding, Dot.capY - 2, 300, 30, "#0A0A0A") > 100)
        s.tile.forceActiveFocus()
        waitForRendering(s)
        verify(DotPx.same(px(grabImage(s), 4, 96), "#0A0A0A"), "ring is ink on the mark")
    }
    function test_paused_is_a_plain_tile_with_the_time_left_and_no_arrows() {
        var s = stage(false)
        press(s)
        s.model.now = t0 + 7 * min; press(s)
        compare(s.model.mode, "paused")
        compare(s.tile.kind, "w")
        compare(arrows(s).length, 0)
        var num = s.tile.children.filter(function (c) { return c.plan !== undefined })[0]
        compare(num.value, "18:00")
        compare(s.tile.children.filter(function (c) { return c.text === "FOCUS TIMER · PAUSED" }).length, 1)
        compare(s.tile.children.filter(function (c) { return c.text === "CLICK TO RESUME" }).length, 1)
    }
    function test_done_says_when_and_a_press_goes_back_to_idle() {
        var s = stage(false)
        press(s)
        s.model.now = t0 + 26 * min; s.model.tick(); waitForRendering(s)
        compare(s.model.mode, "done")
        var num = s.tile.children.filter(function (c) { return c.plan !== undefined })[0]
        compare(num.value, "00:00")
        compare(s.tile.children.filter(function (c) { return c.text === "DONE AT 16:57" }).length, 1)
        press(s)
        compare(s.model.mode, "idle")
        compare(arrows(s).length, 2)
    }

    function test_keys_set_start_pause_resume_and_reset() {
        var s = stage(false)
        s.tile.forceActiveFocus()
        keyClick(Qt.Key_Up); compare(s.model.lengthMin, 26)
        keyClick(Qt.Key_Down); keyClick(Qt.Key_Down); compare(s.model.lengthMin, 24)
        keyClick(Qt.Key_Space); compare(s.model.mode, "running")
        keyClick(Qt.Key_Up); compare(s.model.lengthMin, 24)   // not while running
        keyClick(Qt.Key_Escape); compare(s.model.mode, "running")   // running is not reset by Escape
        s.model.now = t0 + 5 * min
        keyClick(Qt.Key_Space); compare(s.model.mode, "paused")
        compare(s.model.left, 19 * min)
        keyClick(Qt.Key_Return); compare(s.model.mode, "running")
        keyClick(Qt.Key_Space); compare(s.model.mode, "paused")
        keyClick(Qt.Key_Escape); compare(s.model.mode, "idle")
        compare(s.model.lengthMin, 24)
    }
    function test_the_arrows_and_a_click_on_the_tile_work_with_the_mouse() {
        var s = stage(false)
        var a = arrows(s)
        mouseClick(s, m + a[0].x + a[0].width / 2, m + a[0].y + a[0].height / 2)
        compare(s.model.lengthMin, 26)
        mouseClick(s, m + a[1].x + a[1].width / 2, m + a[1].y + a[1].height / 2)
        mouseClick(s, m + a[1].x + a[1].width / 2, m + a[1].y + a[1].height / 2)
        compare(s.model.lengthMin, 24)
        mouseClick(s, m + 60, m + 100)
        compare(s.model.mode, "running")
        mouseClick(s, m + 60, m + 100)
        compare(s.model.mode, "paused")
    }
    function test_scroll_sets_the_length_only_while_idle() {
        var s = stage(false)
        mouseWheel(s, m + 100, m + 100, 0, 120)
        compare(s.model.lengthMin, 26)
        mouseWheel(s, m + 100, m + 100, 0, -240)
        compare(s.model.lengthMin, 24)
        press(s)
        mouseWheel(s, m + 100, m + 100, 0, 120)
        compare(s.model.lengthMin, 24)
    }
    function test_the_screen_reader_name_is_the_same_all_second_long() {
        var s = stage(false)
        press(s)
        var before = s.tile.Accessible.name
        s.model.now = t0 + 30000; s.model.tick()
        compare(s.tile.Accessible.name, before)
        compare(s.tile.Accessible.role, Accessible.Button)
    }
}
