import QtQuick
import QtTest
import "../../desktop/nizho-ribbon-dock/qml" as Dock
import "pixels.js" as Pixels

// The divider in the app menu of the Ribbon Dock: whole screen pixels wherever the menu opens.
TestCase {
    id: test
    name: "LineDockMenu"
    when: windowShown
    width: 100
    height: 100
    visible: true

    readonly property real ratio: Window.window ? Window.window.devicePixelRatio : 1

    QtObject {
        id: dock
        property real sizeFactor: 1
        property real dpr: test.ratio
        property var screen: null
        property real dockH: 560
        property var lay: ({ top: 0, trashCx: 0 })
        property bool trashFull: false
        property var pal: ({ menu: "#ffffff", menuedge: "#0000ff", sep: "#404040", ink: "#ffffff", ink2: "#ffffff", plate: "#ffffff", focus: "#ffffff" })
        function taskAt(slot) { return { cx: 200, running: false, model: { AppName: "Hill", ChildCount: 1 } } }
        function isPinned(slot) { return true }
    }
    Dock.DockMenu { id: menu; dock: dock }

    // The first frame after a change can still be the one before it.
    function drawn(item) { wait(20); waitForRendering(item, 40) }
    function test_the_divider_is_whole_pixels_wherever_the_menu_is() {
        ignoreWarning(/image:\/\/dock/)
        ignoreWarning(/image:\/\/dock/)
        menu.openFor(0)
        for (var i = 0; i < 9; i++) {
            dock.dockH = 560 + i
            drawn(menu.contentItem)
            var img = grabImage(menu.contentItem)
            compare(Pixels.runs(img, Math.round(200 * ratio), Math.floor(380 * ratio), "#404040", false), [Math.max(1, Math.floor(ratio))], menu.my + " at " + ratio)
        }
        menu.close()
    }
}
