import QtQuick
import QtTest
import "../../desktop/plasma-launcher/contents/ui" as Launcher

// The line from the words typed to the first result: it runs along the search box, never through it.
TestCase {
    id: test
    name: "LauncherLine"
    when: windowShown
    width: 400
    height: 300
    visible: true
    readonly property real ratio: Window.window ? Window.window.devicePixelRatio : 1

    Rectangle {
        id: sheet
        width: 400
        height: 300
        color: "#ffffff"
        Item { id: box; x: 11; y: 14; width: 180; height: 34 }
        Launcher.SearchLine { id: line; anchors.fill: parent; box: box; from: 40; to: 90; edge: 12; end: 130; color: "#ff0000" }
    }

    function red(img, x, y) { return img.green(Math.round(x * ratio), Math.round(y * ratio)) < 200 }
    function test_it_never_enters_the_box_data() {
        return [{ tag: "short word", to: 60, y: 14 }, { tag: "long words", to: 180, y: 14 }, { tag: "between pixels", to: 90, y: 14.4 }]
    }
    function test_it_never_enters_the_box(data) {
        line.to = data.to
        box.y = data.y
        wait(20); waitForRendering(sheet, 60)
        var img = grabImage(sheet), inside = 0
        for (var y = Math.ceil(box.y * ratio); y < Math.floor((box.y + box.height - 3) * ratio); y++)
            for (var x = Math.ceil(box.x * ratio); x < Math.floor((box.x + box.width) * ratio); x++)
                if (img.green(x, y) < 200) inside++
        compare(inside, 0, "pixels of the line inside the box")
        // It is there: under the words, and beside the first result down to its end.
        verify([-1, 0, 1].some(d => red(img, data.to - 4, line.under + d)), "under the words")
        verify(red(img, line.edge + 0.5, 100) || red(img, line.edge, 100), "beside the result")
        verify(!red(img, line.edge + 0.5, 140), "not below the result")
    }
}
