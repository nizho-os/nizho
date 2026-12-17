import QtQuick
import QtTest
import "../../desktop/plasma-spaces/contents/ui"

// The Spaces widget's drawing: the bar and the list, driven with the keyboard.
Item {
    id: root
    width: 400
    height: 400

    readonly property var three: [
        { id: "w", name: "Work", icon: "nizho-space-work-symbolic" },
        { id: "s", name: "Study", icon: "nizho-space-study-symbolic" },
        { id: "p", name: "Personal", icon: "nizho-space-personal-symbolic" }
    ]

    Component {
        id: fakeIcon
        Rectangle {
            property string iconName: ""
            property int iconSize: 16
            property color iconColor: "black"
            implicitWidth: iconSize
            implicitHeight: iconSize
            color: iconColor
        }
    }

    SpaceList {
        id: list
        spaces: root.three
        currentId: "s"
        iconComponent: fakeIcon
    }
    SpacesBar {
        id: bar
        y: 300
        mode: "spaces"
        spaces: root.three
        currentId: "s"
        iconComponent: fakeIcon
    }

    SignalSpy { id: chosen; target: list; signalName: "chosen" }
    SignalSpy { id: edit; target: list; signalName: "editSpaces" }
    SignalSpy { id: add; target: list; signalName: "newSpace" }
    SignalSpy { id: closing; target: list; signalName: "closeRequested" }
    SignalSpy { id: toggled; target: bar; signalName: "listToggled" }

    TestCase {
        name: "SpacesViews"
        when: windowShown

        function init() {
            chosen.clear(); edit.clear(); add.clear(); closing.clear(); toggled.clear()
            list.spaces = root.three
            list.currentId = "s"
            bar.mode = "spaces"
            bar.desktopCount = 1
        }

        function test_focus_starts_on_current_row() {
            list.focusCurrent()
            verify(findChild(list, "spaceRow1").activeFocus)
        }

        function test_down_enter_chooses_next() {
            list.focusCurrent()
            keyClick(Qt.Key_Down)
            keyClick(Qt.Key_Return)
            compare(chosen.count, 1)
            compare(chosen.signalArguments[0][0], "p")
        }

        function test_down_reaches_new_and_edit() {
            list.focusCurrent()
            keyClick(Qt.Key_Down)
            keyClick(Qt.Key_Down)
            verify(findChild(list, "newSpaceRow").activeFocus)
            keyClick(Qt.Key_Return)
            compare(add.count, 1)
        }

        function test_end_enter_edits_spaces() {
            list.focusCurrent()
            keyClick(Qt.Key_End)
            keyClick(Qt.Key_Return)
            compare(edit.count, 1)
            compare(chosen.count, 0)
        }

        function test_home_does_not_wrap() {
            list.focusCurrent()
            keyClick(Qt.Key_Home)
            keyClick(Qt.Key_Up)
            verify(findChild(list, "spaceRow0").activeFocus)
        }

        function test_escape_closes() {
            list.focusCurrent()
            keyClick(Qt.Key_Escape)
            compare(closing.count, 1)
        }

        function test_check_only_on_current_row() {
            for (var i = 0; i < 3; i++) {
                compare(findChild(findChild(list, "spaceRow" + i), "check").visible, i === 1)
            }
        }

        function test_accessible_names() {
            compare(findChild(list, "spaceRow1").Accessible.name, "Space Study, current")
            compare(findChild(list, "spaceRow0").Accessible.name, "Space Work")
            compare(findChild(list, "newSpaceRow").Accessible.name, "New space")
            compare(findChild(list, "editSpacesRow").Accessible.name, "Edit spaces")
            compare(list.Accessible.name, "Spaces")
        }

        function test_empty_name() {
            list.spaces = [{ id: "a", name: "", icon: "nizho-space-other-symbolic" }, root.three[0]]
            list.currentId = "a"
            compare(findChild(findChild(list, "spaceRow0"), "rowText").text, "Unnamed space")
            compare(findChild(list, "spaceRow0").Accessible.name, "Space Unnamed space, current")
        }

        function test_bar_spaces_mode() {
            compare(findChild(bar, "spaceName").text, "Study")
            var button = findChild(bar, "spaceButton")
            verify(button.visible)
            button.forceActiveFocus()
            keyClick(Qt.Key_Return)
            compare(toggled.count, 1)
            compare(button.Accessible.name, "Space Study, current. Show spaces")
            compare(findChild(bar, "peak1").Accessible.name, "Space Study, current")
            compare(findChild(bar, "peak0").Accessible.name, "Space Work")
        }

        function test_bar_long_name_is_cut() {
            bar.spaces = [{ id: "a", name: "A very long space name", icon: "x" }, root.three[0]]
            bar.currentId = "a"
            compare(findChild(bar, "spaceName").text, "A very long\u2026")
            bar.spaces = root.three
            bar.currentId = "s"
        }

        function test_bar_desktops_mode() {
            bar.mode = "desktops"
            bar.desktopCount = 3
            bar.currentDesktop = 1
            verify(!findChild(bar, "spaceButton").visible)
            compare(findChild(bar, "peak1").Accessible.name, "Desktop 2, current")
            compare(findChild(bar, "peak0").Accessible.name, "Desktop 1")
        }
    }
}
