import QtQuick
import QtTest
import org.kde.kirigami as Kirigami
import "../qml/WidgetPx.js" as DotPx
import "../../desktop/plasma-dot-media/contents/ui"
import "../../desktop/plasma-dot-media/contents/ui/text.js" as M
import "../../desktop/plasma-dot-common"

// The real MediaTile on a stage, Light and Dark, at every display scale (run-qml-tests.sh).
TestCase {
    id: testCase
    name: "DotMediaTile"
    width: 900
    height: 500
    when: windowShown
    visible: true

    function tr(s) {
        var args = Array.prototype.slice.call(arguments, 1)
        return s.replace(/%(\d)/g, function (x, n) { return args[n - 1] })
    }
    function p(o) {
        var q = { identity: "Elisa", status: "Playing", canPlay: true, canPause: true, canGoNext: true, canGoPrevious: true,
                  track: "Night Drive", artist: "The Midnight", length: 200, position: 100 }
        for (var k in o) q[k] = o[k]
        return q
    }
    Component {
        id: stageC
        Item {
            id: stage
            property bool darkMode: false
            property var view: M.view(null, testCase.tr)
            property var log: []
            property alias tile: tile
            width: Math.ceil(424 * Screen.devicePixelRatio); height: Math.ceil(216 * Screen.devicePixelRatio)
            Kirigami.Theme.inherit: false
            Kirigami.Theme.colorSet: Kirigami.Theme.Window
            Kirigami.Theme.backgroundColor: darkMode ? "#1b1b1b" : "#fafafa"
            Kirigami.Theme.highlightColor: "#3daee9"
            Rectangle { anchors.fill: parent; color: "#ff00ff" }
            DotFrame {
                x: 12; y: 12
                cols: 2; rows: 1
                width: 400; height: 192
                MediaTile {
                    id: tile
                    anchors.fill: parent
                    view: stage.view
                    tr: testCase.tr
                    onPrevious: stage.log = stage.log.concat(["prev"])
                    onPlayPause: stage.log = stage.log.concat(["play"])
                    onNext: stage.log = stage.log.concat(["next"])
                }
            }
        }
    }
    function stage(dark, player) {
        var s = createTemporaryObject(stageC, this, { darkMode: dark, view: M.view(player, testCase.tr) })
        verify(s)
        waitForRendering(s)
        return s
    }
    function control(s, name) {
        var out = null
        function walk(it) {
            for (var i = 0; i < it.children.length; i++) {
                if (it.children[i].objectName === name) out = it.children[i]
                walk(it.children[i])
            }
        }
        walk(s.tile)
        verify(out, name)
        return out
    }
    function clickAt(s, c) {
        var pt = c.mapToItem(s, c.width / 2, c.height / 2)
        mouseClick(s, pt.x, pt.y)
    }

    function test_the_tile_is_inverted_and_has_the_wall_size() {
        for (var d = 0; d < 2; d++) {
            var s = stage(d === 1, null)
            compare(s.tile.kind, "inv")
            compare(s.tile.width, 400)
            compare(s.tile.height, 192)
        }
    }
    function test_no_player_shows_idle_rows_and_clicks_do_nothing() {
        var s = stage(false, null)
        compare(control(s, "title").text, "NOT PLAYING")
        compare(control(s, "line2").text, "NO PLAYER FOUND")
        compare(control(s, "progress").lit, 0)
        clickAt(s, control(s, "previous")); clickAt(s, control(s, "playPause")); clickAt(s, control(s, "next"))
        compare(s.log.length, 0)
        keyClick(Qt.Key_Space); keyClick(Qt.Key_Left); keyClick(Qt.Key_Right)
        compare(s.log.length, 0)
    }
    function test_playing_progress_and_buttons_work_by_click_and_key() {
        var s = stage(true, p({}))
        compare(control(s, "title").text, "Night Drive")
        compare(control(s, "progress").lit, 15)
        clickAt(s, control(s, "previous")); clickAt(s, control(s, "playPause")); clickAt(s, control(s, "next"))
        compare(s.log.join(","), "prev,play,next")
        s.tile.forceActiveFocus()
        keyClick(Qt.Key_Space); keyClick(Qt.Key_Left); keyClick(Qt.Key_Right)
        compare(s.log.join(","), "prev,play,next,play,prev,next")
    }
    function test_play_is_lit_only_when_the_player_can_play() {
        var s = stage(false, p({ status: "Stopped", canPlay: false }))
        compare(control(s, "playPause").enabledControl, false)
        clickAt(s, control(s, "playPause"))
        compare(s.log.length, 0)
        var t = stage(false, p({ status: "Stopped", canPlay: true }))
        compare(control(t, "playPause").enabledControl, true)
        compare(control(t, "previous").enabledControl, false)
        compare(control(t, "next").enabledControl, false)
        clickAt(t, control(t, "playPause"))
        compare(t.log.join(","), "play")
    }
    function test_pause_glyph_while_playing_and_play_glyph_while_paused() {
        compare(control(stage(false, p({})), "playPause").glyph, "pause")
        compare(control(stage(false, p({ status: "Paused" })), "playPause").glyph, "play")
    }
    function test_rows_do_not_move_between_idle_and_playing() {
        var a = stage(false, null), b = stage(false, p({}))
        compare(control(a, "title").y, control(b, "title").y)
        compare(control(a, "line2").y, control(b, "line2").y)
        compare(control(a, "progress").y, control(b, "progress").y)
        compare(control(a, "playPause").mapToItem(a, 0, 0).y, control(b, "playPause").mapToItem(b, 0, 0).y)
    }
    function test_nothing_is_taller_than_the_tile_and_no_dead_band() {
        var s = stage(false, p({}))
        var t = s.tile, pad = Dot.padding
        var rowsBottom = control(s, "playPause").mapToItem(t, 0, 0).y + 48
        verify(rowsBottom <= t.height - pad + 0.5, "controls inside padding " + rowsBottom)
        // The empty band between the progress bar and the controls is no taller than a text row (22 px).
        var gap = control(s, "playPause").mapToItem(t, 0, 0).y - (control(s, "progress").y + control(s, "progress").height)
        verify(gap <= 22, "band " + gap)
        // the dots sit 4 px lower than the caption rhythm so no empty band is taller than 24 px (the still's limit)
    }
    function test_controls_are_whole_device_pixels() {
        var s = stage(false, p({})), d = Screen.devicePixelRatio
        var y = control(s, "playPause").mapToItem(s.tile, 0, 0).y
        verify(Math.abs(y * d - Math.round(y * d)) < 0.001)
        var x = control(s, "previous").mapToItem(s.tile, 0, 0).x
        verify(Math.abs(x * d - Math.round(x * d)) < 0.001)
    }
}
