import QtQuick
import QtTest
import "../../desktop/plasma-spaces/contents/ui/spaces.js" as S

// What the Spaces widget shows and how the list moves focus.
TestCase {
    name: "SpacesLogic"

    readonly property int up: 0x01000013
    readonly property int down: 0x01000015
    readonly property int home: 0x01000010
    readonly property int end: 0x01000011

    function test_mode() {
        compare(S.mode(1, 1), "hidden")
        compare(S.mode(1, 3), "desktops")
        compare(S.mode(0, 3), "desktops")
        compare(S.mode(0, 0), "hidden")
        compare(S.mode(2, 1), "spaces")
        compare(S.mode(4, 3), "spaces")
    }

    function test_spacesFrom() {
        var names = { a: "  Work ", b: "Study", c: "   " }
        var icons = { a: "nizho-space-work-symbolic", b: "", c: "x" }
        var r = S.spacesFrom(["c", "a", "b"], function (id) { return names[id] }, function (id) { return icons[id] })
        compare(r.length, 3)
        compare(r[0].id, "c")
        compare(r[0].name, "")
        compare(r[1].name, "Work")
        compare(r[1].icon, "nizho-space-work-symbolic")
        compare(r[2].icon, "nizho-space-other-symbolic")
        compare(S.spacesFrom([], null, null).length, 0)
    }

    function test_indexOfId() {
        var s = [{ id: "a" }, { id: "b" }]
        compare(S.indexOfId(s, "b"), 1)
        compare(S.indexOfId(s, "z"), -1)
        compare(S.indexOfId([], "a"), -1)
    }

    function test_moveFocus() {
        compare(S.moveFocus(0, 4, up), 0)
        compare(S.moveFocus(3, 4, down), 3)
        compare(S.moveFocus(1, 4, down), 2)
        compare(S.moveFocus(2, 4, up), 1)
        compare(S.moveFocus(2, 4, home), 0)
        compare(S.moveFocus(1, 4, end), 3)
        compare(S.moveFocus(1, 4, 0x41), 1)
        compare(S.moveFocus(0, 0, down), -1)
    }
}
