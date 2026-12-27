import QtQuick
import QtTest
import org.kde.kirigami as Kirigami
import "../qml/WidgetPx.js" as DotPx
import "../../desktop/plasma-dot-common"

TestCase {
    name: "DotTile"
    width: 600
    height: 600
    when: windowShown
    visible: true

    // The tile sits on a magenta backdrop; a "transparent" pixel is one where the backdrop shows.
    readonly property color backdrop: "#ff00ff"

    Component {
        id: stageC
        Item {
            id: stage
            property bool darkMode: false
            property string kind: "w"
            property string shape: "square"
            property alias tile: t
            width: DotPx.stage(200, Screen.devicePixelRatio); height: DotPx.stage(200, Screen.devicePixelRatio)
            Kirigami.Theme.inherit: false
            Kirigami.Theme.colorSet: Kirigami.Theme.Window
            Kirigami.Theme.backgroundColor: darkMode ? "#1b1b1b" : "#fafafa"
            Kirigami.Theme.highlightColor: "#3daee9"
            Rectangle { anchors.fill: parent; color: "#ff00ff" }
            DotTile { id: t; x: 4; y: 4; width: 192; height: 192; kind: stage.kind; shape: stage.shape }
        }
    }

    function isColour(img, x, y, c) {
        return DotPx.same(DotPx.px(img, x, y, Screen.devicePixelRatio), c)
    }
    // Tile pixel (x, y) is stage pixel (x + 4, y + 4), in logical pixels.
    function at(x, y) { return [x + 4, y + 4] }

    function test_stepped_corner_and_body_in_every_kind_and_mode() {
        var kinds = ["w", "inv", "acc"]
        for (var d = 0; d < 2; d++) {
            for (var k = 0; k < kinds.length; k++) {
                var s = createTemporaryObject(stageC, this, { darkMode: d === 1, kind: kinds[k] })
                verify(s)
                compare(s.tile.dark, d === 1)
                waitForRendering(s)
                var img = grabImage(s)
                var tag = kinds[k] + (d ? "-dark" : "-light")
                var want = s.tile.bg
                var clear = [[0, 0], [3, 3], [191, 0], [188, 3], [0, 191], [3, 188], [191, 191], [188, 188]]
                for (var i = 0; i < clear.length; i++) {
                    var p = at(clear[i][0], clear[i][1])
                    verify(isColour(img, p[0], p[1], backdrop), tag + " " + clear[i] + " should show the backdrop")
                }
                var solid = [[4, 0], [0, 4], [96, 96], [187, 0], [191, 4], [4, 191], [0, 187], [191, 187]]
                for (i = 0; i < solid.length; i++) {
                    p = at(solid[i][0], solid[i][1])
                    verify(isColour(img, p[0], p[1], want), tag + " " + solid[i] + " should be the tile colour")
                }
            }
        }
    }

    function test_circle_keeps_round_corners() {
        var s = createTemporaryObject(stageC, this, { shape: "circle" })
        waitForRendering(s)
        var img = grabImage(s)
        verify(isColour(img, 4, 4, backdrop))
        compare(DotPx.px(img, 4 + 96, 4 + 96, Screen.devicePixelRatio).a, 255)
        verify(isColour(img, 100, 100, s.tile.bg))
    }
}
