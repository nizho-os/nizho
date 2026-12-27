import QtQuick
import QtTest
import org.kde.kirigami as Kirigami
import "../qml/WidgetPx.js" as DotPx
import "../../desktop/plasma-dot-common"

// The focus ring of DotTile: 2 px inside the tile edge (one step in), in the mark's small-mark colour, ink on an
// accent tile; and the mark colours of an accent tile for orange and for Nizho green.
TestCase {
    name: "DotRing"
    width: 600
    height: 600
    when: windowShown
    visible: true

    Component {
        id: stageC
        Item {
            id: stage
            property bool darkMode: false
            property string kind: "w"
            property color highlight: "#3daee9"
            property bool focused: true
            property alias tile: t
            width: DotPx.stage(200, Screen.devicePixelRatio); height: DotPx.stage(200, Screen.devicePixelRatio)
            Kirigami.Theme.inherit: false
            Kirigami.Theme.colorSet: Kirigami.Theme.Window
            Kirigami.Theme.backgroundColor: darkMode ? "#1b1b1b" : "#fafafa"
            Kirigami.Theme.highlightColor: highlight
            Rectangle { anchors.fill: parent; color: "#ff00ff" }
            DotTile { id: t; x: 4; y: 4; width: 192; height: 192; kind: stage.kind; interactive: true }
        }
    }
    function make(props) {
        var s = createTemporaryObject(stageC, this, props)
        verify(s)
        if (props.focused !== false)
            s.tile.forceActiveFocus()
        waitForRendering(s)
        return s
    }
    function at(img, x, y) { return DotPx.px(img, x + 4, y + 4, Screen.devicePixelRatio) }

    function check(props, ring, bg, tag) {
        var s = make(props), d = Screen.devicePixelRatio
        var img = grabImage(s)
        verify(s.tile.activeFocus, tag)
        compare(String(s.tile.ringColour).toUpperCase(), ring.toUpperCase(), tag + " ring colour")
        // Outermost pixels of the tile are the tile colour; the ring starts one step (4 px) in and is 2 px wide.
        verify(DotPx.same(at(img, 0, 96), bg), tag + " tile edge is the tile colour")
        verify(DotPx.same(at(img, 2, 96), bg), tag + " no ring on the edge")
        verify(DotPx.same(at(img, 4, 96), ring), tag + " ring pixel 1")
        verify(DotPx.same(at(img, 5, 96), ring), tag + " ring pixel 2")
        verify(DotPx.same(at(img, 6.5, 96), bg), tag + " inside the ring")
        verify(DotPx.same(at(img, 96, 4), ring), tag + " top of the ring")
        verify(DotPx.same(at(img, 187, 96), ring), tag + " right of the ring")
        verify(DotPx.same(DotPx.px(img, 2, 96, d), "#ff00ff"), tag + " nothing outside the tile")
    }
    function test_light_orange() { check({ kind: "w" }, "#C2410C", "#FFFFFF", "light") }
    function test_dark_orange() { check({ kind: "w", darkMode: true }, "#F05A24", "#161616", "dark") }
    function test_light_green() { check({ kind: "w", highlight: "#4db491" }, "#1F7A5C", "#FFFFFF", "light green") }
    function test_dark_green() { check({ kind: "w", darkMode: true, highlight: "#4db491" }, "#4DB491", "#161616", "dark green") }
    function test_on_an_accent_tile_the_ring_is_ink() {
        check({ kind: "acc" }, "#0A0A0A", "#F05A24", "acc orange")
        check({ kind: "acc", highlight: "#4db491" }, "#0A0A0A", "#4DB491", "acc green")
    }
    function test_an_accent_that_is_not_ours_falls_back_to_orange() {
        var s = make({ kind: "acc", highlight: "#3daee9" })
        compare(String(s.tile.bg).toUpperCase(), "#F05A24")
        compare(String(s.tile.dim).toUpperCase(), "#C24A1F")
    }
    function test_green_accent_tile_colours() {
        var s = make({ kind: "acc", highlight: "#4db491" })
        compare(String(s.tile.bg).toUpperCase(), "#4DB491")
        compare(String(s.tile.dim).toUpperCase(), "#409276")
        compare(String(s.tile.fg).toUpperCase(), "#0A0A0A")
    }
    function test_no_ring_without_focus_or_when_not_interactive() {
        var s = make({ kind: "w", focused: false }), d = Screen.devicePixelRatio
        verify(!s.tile.activeFocus)
        verify(DotPx.same(at(grabImage(s), 4, 96), "#FFFFFF"))
        s.tile.interactive = false
        s.tile.forceActiveFocus()
        waitForRendering(s)
        verify(DotPx.same(at(grabImage(s), 4, 96), "#FFFFFF"))
        verify(d > 0)
    }
}
