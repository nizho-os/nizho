import QtQuick
import QtTest
import org.kde.kirigami as Kirigami
import "../qml/WidgetPx.js" as DotPx
import "../../desktop/plasma-dot-toggles/contents/ui/text.js" as Toggles
import "../../desktop/plasma-dot-common"

// The Dot toggles tile (desktop/plasma-dot-toggles/contents/ui/main.qml) rebuilt from the same shared pieces and the
// same text.js with fixed states. Run at every display scale by scripts/run-qml-tests.sh; each check is on whole device
// pixels.
TestCase {
    name: "DotTogglesTile"
    width: 900
    height: 500
    when: windowShown
    visible: true

    readonly property real m: 12
    function i18n(s) { return s }

    Component {
        id: stageC
        Item {
            id: stage
            property bool darkMode: false
            property var system: ({ wifi: { available: true, on: true }, dnd: { available: true, on: false },
                                    night: { available: true, on: true }, mic: { available: true, on: false } })
            property int toggledCount: 0
            property string lastToggled: ""
            readonly property var list: Toggles.items(system, i18n)
            property alias tile: t
            property alias squares: squares
            width: Math.ceil(216 * Screen.devicePixelRatio); height: Math.ceil(216 * Screen.devicePixelRatio)
            Kirigami.Theme.inherit: false
            Kirigami.Theme.colorSet: Kirigami.Theme.Window
            Kirigami.Theme.backgroundColor: darkMode ? "#1b1b1b" : "#fafafa"
            Kirigami.Theme.highlightColor: "#3daee9"
            Rectangle { anchors.fill: parent; color: "#ff00ff" }
            DotFrame {
                x: 12; y: 12
                width: 192; height: 192
                DotTile {
                    id: t
                    anchors.fill: parent
                    kind: "w"
                    Repeater {
                        id: squares
                        model: 4
                        DotSquare {
                            required property int index
                            readonly property var modelData: stage.list[index]
                            x: Dot.padding - 8 + (index % 2) * 88
                            y: Dot.padding - 8 + Math.floor(index / 2) * 88
                            icon: modelData.icon
                            mode: modelData.mode
                            accessibleName: modelData.name
                            accessibleDescription: modelData.description
                            onToggled: { stage.toggledCount++; stage.lastToggled = modelData.id }
                            onMoveRequested: function (dx, dy) {
                                var i = Toggles.neighbour(stage.list, index, dx, dy)
                                if (i !== index)
                                    squares.itemAt(i).forceActiveFocus()
                            }
                        }
                    }
                }
            }
        }
    }

    function stage(dark, system) {
        var p = { darkMode: dark }
        if (system)
            p.system = system
        var s = createTemporaryObject(stageC, this, p)
        verify(s)
        waitForRendering(s)
        return s
    }
    // The centre of square i on the stage, in logical pixels; its top-left corner for an offset.
    function corner(i) { return { x: m + 12 + (i % 2) * 88, y: m + 0 + 12 + Math.floor(i / 2) * 88 } }
    function px(img, x, y) { return DotPx.px(img, x, y, Screen.devicePixelRatio) }
    function count(img, x, y, w, h, c) {
        var d = Screen.devicePixelRatio, n = 0
        for (var Y = Math.round(y * d); Y < Math.min(img.height, Math.round((y + h) * d)); Y++)
            for (var X = Math.round(x * d); X < Math.min(img.width, Math.round((x + w) * d)); X++)
                if (DotPx.same(DotPx.dev(img, X, Y), c))
                    n++
        return n
    }

    function check(dark) {
        var s = stage(dark), tag = dark ? "dark" : "light", tone = s.tile.dark ? "dark" : "light"
        var img = grabImage(s)
        var tile = dark ? "#161616" : "#FFFFFF", ink = dark ? "#F2F2F0" : "#0A0A0A", dim = dark ? "#363636" : "#DFDFDF"
        // Square 0 (Wi-Fi) is on: ink, with its icon in the tile colour; square 1 (moon) off: grey.
        var c0 = corner(0), c1 = corner(1)
        verify(DotPx.same(px(img, c0.x + 40, c0.y + 6), ink), tag + " on square is ink")
        verify(DotPx.same(px(img, c1.x + 40, c1.y + 6), dim), tag + " off square is grey")
        verify(DotPx.same(px(img, c0.x + 1, c0.y + 1), tile), tag + " the square's stepped corner shows the tile")
        verify(count(img, c0.x, c0.y, 80, 80, tile) > 100, tag + " icon in the tile colour on the on square")
        var sub = dark ? "#9C9C9C" : "#5C5C5C"
        verify(count(img, c1.x, c1.y, 80, 80, sub) > 100, tag + " icon in the caption colour on the off square")
        // Nothing but tile colour between squares.
        verify(DotPx.same(px(img, c0.x + 84, c0.y + 40), tile), tag + " gap between squares")
        // Squares are 80 px and whole device pixels apart.
        compare(s.squares.itemAt(0).width, 80)
        compare(s.squares.itemAt(3).x - s.squares.itemAt(2).x, 88)
        // The grid sits inside the tile: 12 px from the left, 180 from the right.
        verify(s.squares.itemAt(1).x + 80 <= 192 - 12 + 0.0001)
        verify(tone.length > 0)
    }
    function test_light() { check(false) }
    function test_dark() { check(true) }

    function test_an_unavailable_switch_has_no_square_a_faint_icon_and_is_skipped_by_tab() {
        var sys = { wifi: { available: false, on: false }, dnd: { available: true, on: false },
                    night: { available: false, on: false }, mic: { available: true, on: false } }
        var s = stage(false, sys), img = grabImage(s)
        var c = corner(0)
        verify(DotPx.same(px(img, c.x + 40, c.y + 6), "#FFFFFF"), "no square")
        verify(count(img, c.x, c.y, 80, 80, "#B3B3B3") > 100, "a faint icon")
        compare(count(img, c.x, c.y, 80, 80, "#DFDFDF"), 0)
        compare(count(img, c.x, c.y, 80, 80, "#0A0A0A"), 0)
        verify(!s.squares.itemAt(0).activeFocusOnTab)
        verify(!s.squares.itemAt(2).activeFocusOnTab)
        verify(s.squares.itemAt(1).activeFocusOnTab)
        // It cannot be clicked or toggled from the keyboard.
        mouseClick(s, c.x + 40, c.y + 40)
        s.squares.itemAt(0).forceActiveFocus()
        keyClick(Qt.Key_Space)
        compare(s.toggledCount, 0)
        // Both accessible words say it is not available.
        verify(s.squares.itemAt(0).Accessible.description.indexOf("Not available") === 0)
    }

    function test_click_and_space_toggle_an_available_switch() {
        var s = stage(false)
        var c = corner(1)
        mouseClick(s, c.x + 40, c.y + 40)
        compare(s.toggledCount, 1)
        compare(s.lastToggled, "dnd")
        keyClick(Qt.Key_Space)
        compare(s.toggledCount, 2)
        keyClick(Qt.Key_Return)
        compare(s.toggledCount, 3)
    }

    function test_arrow_keys_move_focus_between_squares_and_do_not_toggle() {
        var s = stage(false)
        s.squares.itemAt(0).forceActiveFocus()
        keyClick(Qt.Key_Right); verify(s.squares.itemAt(1).activeFocus, "right")
        keyClick(Qt.Key_Down); verify(s.squares.itemAt(3).activeFocus, "down")
        keyClick(Qt.Key_Left); verify(s.squares.itemAt(2).activeFocus, "left")
        keyClick(Qt.Key_Up); verify(s.squares.itemAt(0).activeFocus, "up")
        keyClick(Qt.Key_Left); verify(s.squares.itemAt(0).activeFocus, "left at the edge stays")
        compare(s.toggledCount, 0)
    }

    function test_the_focus_ring_is_the_mark_colour_four_px_outside_the_square() {
        var s = stage(false)
        s.squares.itemAt(1).forceActiveFocus()
        waitForRendering(s)
        var img = grabImage(s), c = corner(1)
        verify(DotPx.same(px(img, c.x - 4, c.y + 40), "#C2410C"), "ring")
        verify(DotPx.same(px(img, c.x - 3, c.y + 40), "#C2410C"), "ring second pixel")
        verify(DotPx.same(px(img, c.x - 1, c.y + 40), "#FFFFFF"), "gap between ring and square")
        var d = stage(true)
        d.squares.itemAt(1).forceActiveFocus()
        waitForRendering(d)
        verify(DotPx.same(px(grabImage(d), c.x - 4, c.y + 40), "#F05A24"), "dark ring")
    }

    function test_every_square_is_a_named_checkbox_and_the_state_is_checked() {
        var s = stage(false)
        var names = []
        for (var i = 0; i < 4; i++) {
            var q = s.squares.itemAt(i)
            compare(q.Accessible.role, Accessible.CheckBox)
            names.push(q.Accessible.name)
        }
        compare(names.join(), "Wi-Fi,Do Not Disturb,Night Light,Mute the default microphone")
        compare(s.squares.itemAt(0).Accessible.checked, true)
        compare(s.squares.itemAt(1).Accessible.checked, false)
    }

    function test_no_band_taller_than_a_text_row_is_empty() {
        // The grid (168 px) fills the 192 px tile: at most 12 px above and below, less than one text row (22 px).
        var s = stage(false)
        var top = s.squares.itemAt(0).y, bottom = 192 - (s.squares.itemAt(3).y + 80)
        verify(top <= 22 && bottom <= 22, "top " + top + " bottom " + bottom)
    }
}
