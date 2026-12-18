import QtQuick
import QtTest
import org.kde.kirigami as Kirigami
import "../../desktop/plasma-dot-common"

TestCase {
    name: "DotIcon"
    width: 200
    height: 100
    when: windowShown
    visible: true

    // A tile with a wifi icon in the tile's own text colour; magenta shows through where nothing is drawn.
    Component {
        id: stageC
        Item {
            property bool darkMode: false
            property alias icon: i
            width: 100; height: 100
            Kirigami.Theme.inherit: false
            Kirigami.Theme.colorSet: Kirigami.Theme.Window
            Kirigami.Theme.backgroundColor: darkMode ? "#1b1b1b" : "#fafafa"
            Rectangle { anchors.fill: parent; color: "#ff00ff" }
            DotTile { id: t; x: 0; y: 0; width: 100; height: 100
                DotIcon { id: i; name: "wifi"; fg: t.fg; cell: 2; x: 10; y: 10 } }
            property alias tile: t
        }
    }

    function near(a, b) { return Math.abs(a - b) <= 1 }
    function colourIs(img, x, y, c) {
        return near(img.red(x, y), c.r * 255) && near(img.green(x, y), c.g * 255) && near(img.blue(x, y), c.b * 255)
    }

    function check(dark, fgWant, bgWant) {
        var s = createTemporaryObject(stageC, this, { darkMode: dark })
        verify(s)
        compare(s.tile.dark, dark)
        compare(s.icon.width, 48)
        waitForRendering(s)
        var img = grabImage(s)
        // wifi row 4 (y 4) has cells x 7..16 lit; row 4 x 0..6 are empty. Cell (8, 4) -> pixel (10+16+1, 10+8+1).
        verify(colourIs(img, 10 + 8 * 2 + 1, 10 + 4 * 2 + 1, fgWant), "lit cell is the tile's text colour")
        // an empty cell inside the glyph box shows the tile, not the icon colour
        verify(colourIs(img, 10 + 0 * 2 + 1, 10 + 12 * 2 + 1, bgWant), "empty cell is transparent")
        verify(!colourIs(img, 10 + 0 * 2 + 1, 10 + 12 * 2 + 1, fgWant), "empty cell is not drawn in fg")
    }

    function test_lit_cell_is_light_on_dark_and_dark_on_light() {
        check(true, Qt.color("#F2F2F0"), Qt.color("#161616"))
        check(false, Qt.color("#0A0A0A"), Qt.color("#FFFFFF"))
    }

    function test_unknown_name_warns_and_draws_nothing() {
        ignoreWarning(new RegExp("DotIcon: no glyph named 'nope'"))
        var i = createTemporaryObject(Qt.createComponent("../../desktop/plasma-dot-common/DotIcon.qml"), this, { name: "nope" })
        compare(i.runs.length, 0)
    }

    function test_size_follows_the_whole_cell() {
        var c = Qt.createComponent("../../desktop/plasma-dot-common/DotIcon.qml")
        var i = createTemporaryObject(c, this, { name: "wifi", cell: 1 })
        compare(i.width, 24)
        i = createTemporaryObject(c, this, { name: "wifi" })
        compare(i.width, 48)
    }
}
