import QtQuick
import QtTest
import org.kde.kirigami as Kirigami
import "../qml/WidgetPx.js" as DotPx
import "../../desktop/plasma-dot-common"

TestCase {
    name: "DotIcon"
    width: 400
    height: 300
    when: windowShown
    visible: true

    // A tile with a wifi icon in the tile's own text colour; magenta shows through where nothing is drawn.
    Component {
        id: stageC
        Item {
            property bool darkMode: false
            property alias icon: i
            width: DotPx.stage(100, Screen.devicePixelRatio); height: DotPx.stage(100, Screen.devicePixelRatio)
            Kirigami.Theme.inherit: false
            Kirigami.Theme.colorSet: Kirigami.Theme.Window
            Kirigami.Theme.backgroundColor: darkMode ? "#1b1b1b" : "#fafafa"
            Rectangle { anchors.fill: parent; color: "#ff00ff" }
            DotTile { id: t; x: 0; y: 0; width: 100; height: 100
                DotIcon { id: i; name: "wifi"; fg: t.fg; cell: 2; x: 8; y: 8 } }
            property alias tile: t
        }
    }

    function check(dark, fgWant, bgWant) {
        var s = createTemporaryObject(stageC, this, { darkMode: dark })
        verify(s)
        compare(s.tile.dark, dark)
        compare(s.icon.width, 24 * s.icon.unit)
        waitForRendering(s)
        var img = grabImage(s), d = Screen.devicePixelRatio, u = s.icon.unit
        // wifi row 4 has cells x 7..16 lit; row 12 has only x 6, 7, 16, 17. A cell's centre is 8 + (n + 0.5) * unit.
        var lit = DotPx.px(img, 8 + 8.5 * u, 8 + 4.5 * u, d)
        verify(DotPx.same(lit, fgWant), "lit cell is the tile's text colour, got " + DotPx.text(lit))
        // an empty cell inside the glyph box shows the tile, not the icon colour
        var empty = DotPx.px(img, 8 + 0.5 * u, 8 + 12.5 * u, d)
        verify(DotPx.same(empty, bgWant), "empty cell is transparent, got " + DotPx.text(empty))
        verify(!DotPx.same(empty, fgWant), "empty cell is not drawn in fg")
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
        compare(i.width, 24 * i.unit)
        fuzzyCompare(i.width * Screen.devicePixelRatio, Math.round(i.width * Screen.devicePixelRatio), 0.0001)
        i = createTemporaryObject(c, this, { name: "wifi" })
        compare(i.width, 24 * i.unit)
        if (Screen.devicePixelRatio === 1)
            compare(i.width, 48)
    }
}
