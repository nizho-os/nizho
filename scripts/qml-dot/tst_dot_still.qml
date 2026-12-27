import QtQuick
import QtTest
import "../qml/WidgetPx.js" as DotPx
import "DotStill.js" as Still
import "../../desktop/plasma-dot-common"

// The approved still (wall3-orange.png) holds a light and a dark wall. These crops are its captions and foots;
// a DotLabel in the tile's sub colour must paint the same colour in every glyph cell, within 2 per channel.
TestCase {
    name: "DotStill"
    width: 900
    height: 400
    when: windowShown
    visible: true

    Component {
        id: stageC
        Item {
            id: stage
            property string text
            property color bg
            property color fg
            property alias label: l
            width: DotPx.stage(360, Screen.devicePixelRatio); height: DotPx.stage(60, Screen.devicePixelRatio)
            Rectangle { anchors.fill: parent; color: stage.bg }
            DotLabel { id: l; x: 8; y: 8; text: stage.text; color: stage.fg }
        }
    }

    function near(p, hex) {
        var c = Qt.color("#" + hex)
        return Math.abs(p.r - c.r * 255) <= 2 && Math.abs(p.g - c.g * 255) <= 2 && Math.abs(p.b - c.b * 255) <= 2
    }

    function test_captions_and_foots_match_the_still() {
        var names = Object.keys(Still.crops)
        compare(names.length, 14)
        for (var k = 0; k < names.length; k++) {
            var crop = Still.crops[names[k]]
            var colours = Dot.colours(crop.kind, crop.dark)
            var s = createTemporaryObject(stageC, this, { text: crop.prefix + crop.text, bg: colours.bg, fg: colours.sub })
            verify(s)
            compare(s.label.supported, true)
            waitForRendering(s)
            var img = grabImage(s), d = Screen.devicePixelRatio, u = s.label.unit, g = s.label.gridOffset
            var wrong = 0, ink = 0
            for (var n = 0; n < crop.rows.length; n++) {
                var cells = crop.rows[n].split(" ")
                for (var m = 0; m < cells.length; m++) {
                    // Box pixel 2m of the still lies in grid cell m + 1 (the grid starts 1.5 cells before the box).
                    var x = 8 + g + (m + crop.prefix.length * 7 + 1.5) * u, y = 8 + g + (n + 1.5) * u
                    var p = DotPx.px(img, x, y, d)
                    if (cells[m] !== crop.rows[0].split(" ")[0] && !near({ r: colours.bg.r * 255, g: colours.bg.g * 255, b: colours.bg.b * 255 }, cells[m])) ink++
                    if (!near(p, cells[m])) wrong++
                }
            }
            verify(ink > 20, names[k] + ": the crop has ink (" + ink + ")")
            if (crop.prefix.length > 0) verify(s.label.supported, names[k] + ": the ~ comes from DotFont, not the fallback Text")
            compare(wrong, 0, names[k] + ": cells that differ from the still by more than 2")
        }
    }
}
