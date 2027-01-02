// A click on a large part of a widget (desktop/plasma-widgets-common/PressArea.qml): once for each press, not for one
// that moved, was held, belongs to a button on top, or was taken away. Together with Plasma's container: qml-plasma.
import QtQuick
import QtTest
import org.nizho.widgets as Widgets

Item {
    id: screen
    width: 400; height: 300
    FocusScope {
        id: tile
        property int keys: 0
        x: 50; y: 50; width: 200; height: 200
        Keys.onSpacePressed: keys++
        Widgets.PressArea { id: area; property int n: 0; anchors.fill: parent; onClicked: { tile.forceActiveFocus(); n++ } }
        MouseArea { id: arrow; property int n: 0; x: 150; y: 20; width: 40; height: 40; onClicked: n++ }
    }
    TestCase {
        name: "PressArea"
        when: windowShown
        function init() { area.n = 0; arrow.n = 0; tile.keys = 0; area.enabled = true; area.visible = true }
        function click() { mouseClick(screen, 100, 200) }
        function test_every_click_counts_once() {
            for (var i = 0; i < 10; i++)
                click()
            compare(area.n, 10)
            wait(500)
            mouseDoubleClickSequence(screen, 100, 200)
            compare(area.n, 12)
        }
        function test_a_button_on_top_keeps_its_click() {
            mouseClick(screen, 220, 90)
            compare([arrow.n, area.n], [1, 0])
        }
        function test_a_press_that_moved_or_was_held_is_no_click() {
            mousePress(screen, 100, 200); mouseMove(screen, 140, 200); mouseMove(screen, 100, 200); mouseRelease(screen, 100, 200)
            mousePress(screen, 100, 200); wait(Application.styleHints.mousePressAndHoldInterval + 100); mouseRelease(screen, 100, 200)
            mousePress(screen, 350, 280); mouseMove(screen, 100, 200); mouseRelease(screen, 100, 200)
            mouseClick(screen, 100, 200, Qt.RightButton)
            compare(area.n, 0)
            click()
            compare(area.n, 1)
        }
        function test_switched_off_or_hidden_during_the_press_data() { return [{ tag: "enabled" }, { tag: "visible" }] }
        function test_switched_off_or_hidden_during_the_press(data) {
            mousePress(screen, 100, 200)
            verify(area.pressed)
            area[data.tag] = false
            mouseRelease(screen, 100, 200)
            compare(area.n, 0)
            verify(!area.pressed)
            area[data.tag] = true
            click()
            compare(area.n, 1)
        }
        function test_a_finger_and_the_keyboard() {
            var f = touchEvent(screen)
            f.press(0, screen, 100, 200).commit(); f.release(0, screen, 100, 200).commit()
            compare(area.n, 1)
            keyClick(Qt.Key_Space)
            compare([tile.keys, area.n], [1, 1])
        }
    }
}
