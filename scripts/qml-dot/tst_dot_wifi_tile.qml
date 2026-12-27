import QtQuick
import QtTest
import org.kde.kirigami as Kirigami
import "../qml/WidgetPx.js" as DotPx
import "../../desktop/plasma-dot-wifi/contents/ui/text.js" as Wifi
import "../../desktop/plasma-dot-common"

// The Dot Wi-Fi tile (desktop/plasma-dot-wifi/contents/ui/main.qml) rebuilt from the same shared pieces and the same
// text.js with fixed values. Run at every display scale by scripts/run-qml-tests.sh; each check is on whole device pixels.
TestCase {
    name: "DotWifiTile"
    width: 900
    height: 500
    when: windowShown
    visible: true

    readonly property real m: 10
    function i18n(s) {
        var args = Array.prototype.slice.call(arguments, 1)
        return s.replace(/%(\d)/g, function (x, n) { return args[n - 1] })
    }

    Component {
        id: stageC
        Item {
            id: stage
            property bool darkMode: false
            property string netState: "connected"
            property var conn: ({ ssid: "HOME-5G", name: "HOME-5G", activating: false })
            property bool showName: true
            property alias tile: t
            property alias icon: ic
            property alias foot: foot
            property alias cap: cap
            width: Math.ceil(212 * Screen.devicePixelRatio); height: Math.ceil(212 * Screen.devicePixelRatio)
            Kirigami.Theme.inherit: false
            Kirigami.Theme.colorSet: Kirigami.Theme.Window
            Kirigami.Theme.backgroundColor: darkMode ? "#1b1b1b" : "#fafafa"
            Rectangle { anchors.fill: parent; color: "#ff00ff" }
            DotFrame {
                x: 10; y: 10
                width: 192; height: 192
                DotTile {
                    id: t
                    anchors.fill: parent
                    kind: "w"
                    readonly property real lineHeight: foot.lineCells * foot.unit
                    readonly property real footTop: Dot.snap(Dot.cardRows(ic.height, Screen.devicePixelRatio).footY - (foot.lines.length - 1) * lineHeight, Screen.devicePixelRatio)
                    DotLabel { id: cap; x: Dot.padding; y: Dot.snap(Dot.capY, Screen.devicePixelRatio); text: "WI-FI"; color: t.sub }
                    DotIcon {
                        id: ic
                        x: Dot.padding
                        y: Dot.snap(Math.min(Dot.cardRows(ic.height, Screen.devicePixelRatio).numY, t.footTop - ic.height - 4), Screen.devicePixelRatio)
                        name: "wifi"; fg: Wifi.lit(stage.netState) ? t.fg : t.sub
                    }
                    DotLabel {
                        id: foot
                        x: Dot.padding; y: t.footTop
                        width: parent.width - Dot.padding * 2
                        text: Wifi.foot(stage.netState, stage.conn, stage.showName, i18n)
                        color: t.sub; wrapMode: Text.WordWrap; maximumLineCount: 2; elide: Text.ElideRight
                    }
                }
            }
        }
    }

    function stage(dark, props) {
        var p = props || {}
        p.darkMode = dark
        var s = createTemporaryObject(stageC, this, p)
        verify(s)
        waitForRendering(s)
        return s
    }
    function count(img, x, y, w, h, c) {
        var d = Screen.devicePixelRatio, n = 0
        for (var Y = Math.round(y * d); Y < Math.min(img.height, Math.round((y + h) * d)); Y++)
            for (var X = Math.round(x * d); X < Math.min(img.width, Math.round((x + w) * d)); X++)
                if (DotPx.same(DotPx.dev(img, X, Y), c))
                    n++
        return n
    }
    function inside(s, label) {
        // All of the label's lines stay inside the tile's padding and above its bottom edge.
        verify(label.x + label.width <= 192 - Dot.padding + 0.0001)
        verify(label.y + label.lines.length * label.lineCells * label.unit <= 192 - 8, "foot bottom " + (label.y + label.lines.length * label.lineCells * label.unit))
    }

    function check(dark) {
        var s = stage(dark), d = Screen.devicePixelRatio, tag = dark ? "dark" : "light"
        var img = grabImage(s)
        var bg = dark ? "#161616" : "#FFFFFF"
        compare(String(s.tile.bg).toUpperCase(), bg)
        verify(DotPx.same(DotPx.px(img, m + 150, m + 100, d), bg), tag + " body")
        verify(s.icon.width >= 48 && s.icon.width <= 58, "icon " + s.icon.width)
        compare(s.icon.width, s.icon.height)
        fuzzyCompare(s.icon.y, Dot.cardRows(s.icon.height, d).numY, 0.0001)   // one line of foot: the wall's row
        verify(count(img, m + s.icon.x, m + s.icon.y, s.icon.width, s.icon.height, s.tile.fg) > 40, tag + " the icon is the text colour while connected")
        compare(s.foot.text, "HOME-5G")
        verify(s.foot.lines.length === 1)
        fuzzyCompare(s.foot.y, Dot.snap(150, d), 0.0001)
        verify(count(img, m + s.foot.x, m + s.foot.y, s.foot.implicitWidth, s.foot.implicitHeight + 6, s.tile.sub) > 40, tag + " network name")
        verify(count(img, m + s.cap.x, m + s.cap.y, s.cap.implicitWidth, s.cap.implicitHeight + 6, s.tile.sub) > 30, tag + " caption")
        inside(s, s.foot)
    }
    function test_light() { check(false) }
    function test_dark() { check(true) }

    function test_not_connected_wraps_to_two_lines_above_the_tile_edge_and_the_icon_is_the_caption_colour() {
        var s = stage(false, { netState: "idle", conn: null }), d = Screen.devicePixelRatio
        var img = grabImage(s)
        compare(s.foot.text, "NOT CONNECTED")
        compare(s.foot.lines.length, 2)
        inside(s, s.foot)
        verify(s.foot.y >= s.icon.y + s.icon.height + 3, "foot clear of the icon: " + s.foot.y)
        compare(count(img, m + s.icon.x, m + s.icon.y, s.icon.width, s.icon.height, s.tile.fg), 0)
        verify(count(img, m + s.icon.x, m + s.icon.y, s.icon.width, s.icon.height, s.tile.sub) > 40)
        verify(d > 0)
    }
    function test_no_adapter_fits_in_two_lines() {
        var s = stage(false, { netState: "noadapter", conn: null })
        compare(s.foot.text, "NO WI-FI ADAPTER")
        compare(s.foot.lines.length, 2)
        inside(s, s.foot)
        verify(s.foot.y >= s.icon.y + s.icon.height + 3)
        verify(s.icon.y >= s.cap.y + s.cap.implicitHeight, "icon below the caption")
    }
    function test_off_and_unknown_are_one_line() {
        var s = stage(false, { netState: "off", conn: null })
        compare(s.foot.text, "OFF")
        verify(s.foot.lines.length === 1)
        var u = stage(false, { netState: "unknown", conn: null })
        compare(u.foot.text, "UNKNOWN")
        verify(u.foot.lines.length === 1)
    }
    function test_a_hidden_name_is_not_drawn() {
        var s = stage(false, { showName: false })
        compare(s.foot.text, "CONNECTED")
        verify(s.foot.text.indexOf("HOME") < 0)
    }
    function test_a_long_name_is_cut_with_an_ellipsis_inside_two_lines() {
        var s = stage(false, { conn: { ssid: "A very long network name that cannot fit", name: "", activating: false } })
        verify(s.foot.lines.length <= 2)
        var last = s.foot.lines[s.foot.lines.length - 1]
        verify(last[last.length - 1] === "\u2026")
        inside(s, s.foot)
    }
}
