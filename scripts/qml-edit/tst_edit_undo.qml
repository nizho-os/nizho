// Edit mode in the desktop itself (desktop/plasma-desktop-edit/EditWidgets.qml): a widget that Plasma's Undo brings
// back stands where it was, and one that is being dragged when the editing ends goes back. The layout is a stand-in that does what Plasma 6.7 was seen to do: Undo puts the widget
// back lower, by the height of the top bar.
import QtQuick
import QtTest
import org.kde.kwindowsystem
import org.nizho.widgets
import "../../desktop/plasma-desktop-edit"

Item {
    id: screen
    width: 1440; height: 852
    // Plasma provides i18n to its desktop; here the English text is used as it is.
    function i18n(text, a, b) { return String(text).replace("%1", a).replace("%2", b) }
    property rect screenGeometry: Qt.rect(0, 0, 1440, 900)
    function i18nc(context, text) { return text }

    Item {
        anchors.fill: parent
        Item {
            id: layout
            property bool carrying: false
            anchors.fill: parent
            function releaseSpace(item) { }
            function positionItem(item) { }
            function save() { saved++ }
            property int saved: 0
        }
    }
    Component {
        id: container
        Item {
            id: box
            property int number
            property QtObject applet: QtObject {
                property QtObject plasmoid: QtObject {
                    property int id: box.number
                    property string pluginName: "org.nizho.widget.clock"
                    property string title: "Clock"
                    property bool destroyed: false
                    property QtObject configuration: QtObject { property string size: "S" }
                    function internalAction(name) {
                        return { trigger: function () { if (name === "remove") { destroyed = true; box.parent = null } } }
                    }
                }
            }
            function undo() { applet.plasmoid.destroyed = false; y += 48; parent = layout }
        }
    }
    Component { id: editing; EditWidgets { anchors.fill: parent; desktop: screen; appletsLayout: layout } }

    TestCase {
        name: "EditUndo"
        when: windowShown
        property var edit
        property var one
        property var two

        function init() {
            one = container.createObject(layout, { number: 11, x: 24, y: 24, width: 160, height: 160 })
            two = container.createObject(layout, { number: 12, x: 200, y: 24, width: 160, height: 160 })
            edit = editing.createObject(screen)
            verify(edit)
            edit.start()
            verify(edit.active)
            wait(100)
        }
        function cleanup() { mouseRelease(edit, 720, 420); DesktopState.locked = false; edit.destroy(); one.destroy(); two.destroy(); wait(0) }
        function at(item) { return [item.x, item.y, item.width, item.height].join(",") }
        function find(root, name) {
            var out = [], all = root.children
            for (var i = 0; i < all.length; i++) {
                if (all[i].objectName === name)
                    out.push(all[i])
                out = out.concat(find(all[i], name))
            }
            return out
        }
        function removeSecond() {
            // The second widget is selected with the pointer and removed with the key.
            mouseClick(edit, 280, 104)
            keyClick(Qt.Key_Delete)
            compare(two.parent, null)
            wait(100)
        }

        function test_undo_while_editing() {
            removeSecond()
            two.undo()
            tryCompare(two, "y", 24)
            compare(at(two), "200,24,160,160"); compare(at(one), "24,24,160,160")
            tryVerify(function () { return find(edit, "frame").length === 2 })
        }
        function test_undo_after_done() {
            removeSecond()
            edit.stop()
            var saved = layout.saved
            two.undo()
            tryCompare(two, "y", 24)
            compare(at(two), "200,24,160,160")
            verify(!edit.active)
            compare(layout.saved, saved + 1, "the place is kept")
        }
        function dragSecond() {
            mousePress(edit, 280, 104)
            mouseMove(edit, 300, 140); mouseMove(edit, 560, 345); mouseMove(edit, 561, 346)
            verify(two.x > 400, "it is on its way: " + at(two))
            verify(layout.carrying)
        }
        function test_a_window_that_opens_during_a_drag() {
            dragSecond()
            KWindowSystem.showingDesktop = false
            verify(!edit.active)
            compare(at(two), "200,24,160,160")
            compare(two.z, 0)
            verify(!layout.carrying)
        }
        function test_locking_the_screen_ends_the_editing() {
            dragSecond()
            DesktopState.locked = true
            verify(!edit.active)
            compare(at(two), "200,24,160,160")
            verify(!layout.carrying)
        }
        function test_a_place_is_only_given_back_once() {
            removeSecond()
            two.undo()
            tryCompare(two, "y", 24)
            two.x = 376; two.parent = null; two.parent = layout
            wait(100)
            compare(at(two), "376,24,160,160")
        }
    }
}
