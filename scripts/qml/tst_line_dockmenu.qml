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
        property string labelText: ""
        property real labelCx: 500
        property real labelTop: 0
        property real width: 1000
        property var pal: ({ menu: "#ffffff", menuedge: "#0000ff", sep: "#404040", ink: "#ffffff", ink2: "#ffffff", plate: "#ffffff", focus: "#ffffff" })
        function taskAt(slot) { return { cx: 200, running: false, model: { AppName: "Hill", ChildCount: 1 } } }
        function isPinned(slot) { return true }
    }
    Dock.DockMenu { id: menu; dock: dock }
    Dock.Label { id: label; dock: dock; text: "Privacy Dashboard" }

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

    // The dock's size follows the screen, the words do not: 13 px in the name and in the menu, on every screen.
    function texts(item, out) {
        for (var i = 0; i < item.children.length; i++) {
            var c = item.children[i]
            if (c.textFormat !== undefined && c.visible && c.text) out.push(c)
            texts(c, out)
        }
        return out
    }
    function test_the_words_keep_their_size() {
        for (var i = 0; i < 4; i++) ignoreWarning(/image:\/\/dock/)
        var first
        ;[1, 32 / 42, 0.9].forEach(function (z) {
            dock.sizeFactor = z
            menu.openFor(0); drawn(menu.contentItem)
            var words = texts(menu.contentItem, [])
            compare(words.length, 4)
            words.concat(texts(label.contentItem, [])).forEach(function (t) { compare(t.font.pixelSize, 13, t.text + " with a dock of " + z) })
            words.forEach(function (t) { verify(t.mapToItem(null, t.width, 0).x <= menu.mx + menu.mw_ - 14, t.text + " has its room") })
            var sizes = [menu.mw_, menu.mh, menu.rowH, label.boxW, label.boxH]
            first = first || sizes
            compare(sizes, first)
            menu.close()
        })
        dock.sizeFactor = 1
    }
}
