import QtQuick
import QtTest
import org.kde.kirigami as Kirigami
import "../qml/WidgetPx.js" as DotPx
import "../../desktop/plasma-dot-privacy/contents/ui"
import "../../desktop/plasma-dot-common"

// The real PrivacyTile on a stage, Light and Dark, at every display scale (run-qml-tests.sh).
TestCase {
    id: testCase
    name: "DotPrivacyTile"
    width: 900
    height: 500
    when: windowShown
    visible: true

    readonly property real m: 12
    function tr(s) {
        var args = Array.prototype.slice.call(arguments, 1)
        return s.replace(/%(\d)/g, function (x, n) { return args[n - 1] })
    }
    function trp(one, many, n) { return tr(n === 1 ? one : many, n) }
    readonly property var ok: ({ DnsStatus: "Encrypted", Firewall: true, PhoneLinkAtHome: false, RemoteLoginAtHome: false, LastCheck: 1000 })

    Component {
        id: stageC
        Item {
            id: stage
            property bool darkMode: false
            property var info: ({ captures: [], nizhod: testCase.ok, recent: ({}), now: 0 })
            property alias tile: tile
            width: Math.ceil(424 * Screen.devicePixelRatio); height: Math.ceil(216 * Screen.devicePixelRatio)
            Kirigami.Theme.inherit: false
            Kirigami.Theme.colorSet: Kirigami.Theme.Window
            Kirigami.Theme.backgroundColor: darkMode ? "#1b1b1b" : "#fafafa"
            Kirigami.Theme.highlightColor: "#3daee9"
            Rectangle { anchors.fill: parent; color: "#ff00ff" }
            DotFrame {
                x: 12; y: 12
                cols: 2; rows: 1
                width: 400; height: 192
                PrivacyTile { id: tile; anchors.fill: parent; info: stage.info; tr: testCase.tr; trp: testCase.trp }
            }
        }
    }
    function stage(dark, info) {
        var s = createTemporaryObject(stageC, this, { darkMode: dark })
        verify(s)
        if (info) s.info = info
        waitForRendering(s)
        return s
    }
    function count(img, x, y, w, h, c) {
        var d = Screen.devicePixelRatio, n = 0
        for (var Y = Math.round((y + m) * d); Y < Math.min(img.height, Math.round((y + m + h) * d)); Y++)
            for (var X = Math.round((x + m) * d); X < Math.min(img.width, Math.round((x + m + w) * d)); X++)
                if (DotPx.same(DotPx.dev(img, X, Y), c))
                    n++
        return n
    }
    function rowItems(s) { return s.tile.children.filter(function (c) { return c.entry !== undefined && c.chip !== undefined }) }
    // Items of a row by type: labels have `text`, chips are Rectangles.
    function labels(s) {
        var out = []
        function walk(it) {
            for (var i = 0; i < it.children.length; i++) {
                var c = it.children[i]
                if (c.text !== undefined && c.visible) out.push(c.text)
                walk(c)
            }
        }
        walk(s.tile)
        return out
    }

    function check_quiet(dark) {
        var s = stage(dark), tag = dark ? "dark" : "light"
        var img = grabImage(s)
        var fg = dark ? "#F2F2F0" : "#0A0A0A", sub = dark ? "#9C9C9C" : "#5C5C5C"
        compare(s.tile.Accessible.role, Accessible.StaticText)
        compare(s.tile.interactive, false)
        var l = labels(s)
        compare(l.filter(function (t) { return t === "NONE SEEN" }).length, 3)
        verify(l.indexOf("ON") >= 0 && l.indexOf("PRIVACY") >= 0 && l.indexOf("FIREWALL") >= 0, l.join())
        verify(count(img, 0, 0, 400, 192, sub) > 300, tag + " dim NONE SEEN / caption")
        verify(count(img, 0, 0, 400, 192, fg) > 300, tag + " labels")
        // Rows are evenly spaced and the last ends at the bottom padding: no band taller than a text row.
        var rows = rowItems(s)
        compare(rows.length, 5)
        for (var i = 1; i < 5; i++)
            verify(Math.abs((rows[i].y - rows[i - 1].y) - 26) <= 1 / Screen.devicePixelRatio + 0.0001, "row pitch " + (rows[i].y - rows[i - 1].y))
        verify(Math.abs((rows[4].y + rows[4].height) - (192 - 20)) < 1.01, "last row at the bottom padding")
        verify(rows[0].y - (Dot.capY + 22) <= 22, "gap under the caption " + (rows[0].y - Dot.capY - 22))
        verify(rows[1].y - (rows[0].y + 22) <= 22)
    }
    function test_quiet_light() { check_quiet(false) }
    function test_quiet_dark() { check_quiet(true) }

    function test_camera_in_use_has_the_icon_in_its_bar_colour_next_to_the_name() {
        for (var d = 0; d < 2; d++) {
            var dark = d === 1
            var s = stage(dark, { captures: [{ kind: "camera", name: "Firefox", app_id: null, path: null, since: 0, source: "program" }],
                                  nizhod: ok, recent: ({}), now: 0 })
            var img = grabImage(s)
            var want = dark ? "#3FBF7F" : "#17714A"
            var row = rowItems(s)[0]
            verify(labels(s).indexOf("FIREFOX") < 0 && labels(s).indexOf("Firefox") >= 0, labels(s).join())
            verify(count(img, row.x, row.y - 2, row.width, 26, want) > 40, (dark ? "dark" : "light") + " camera icon colour")
            // no orange and no red anywhere
            compare(count(img, 0, 0, 400, 192, "#F05A24"), 0)
            compare(count(img, 0, 0, 400, 192, "#B3141C"), 0)
        }
    }
    function test_a_name_from_the_app_is_quoted_with_the_app_name_caption() {
        var s = stage(false, { captures: [{ kind: "microphone", name: "VoxRec", app_id: null, path: null, since: 0, source: "app" }],
                               nizhod: ok, recent: ({}), now: 0 })
        var l = labels(s)
        verify(l.indexOf("\"VoxRec\"") >= 0, l.join())
        verify(l.indexOf("PRIVACY · NAMED BY APP") >= 0, l.join())
        verify(count(grabImage(s), rowItems(s)[1].x, rowItems(s)[1].y - 2, 400, 26, "#8F5300") > 40, "mic icon in the light colour")
    }
    function test_screen_sharing_row_has_the_monitor_icon_in_its_own_colour() {
        for (var d = 0; d < 2; d++) {
            var dark = d === 1
            var s = stage(dark, { captures: [{ kind: "screen", name: "OBS Studio", app_id: null, path: null, since: 0, source: "portal" }],
                                  nizhod: ok, recent: ({}), now: 0 })
            var row = rowItems(s)[2]
            verify(count(grabImage(s), row.x, row.y - 2, row.width, 26, dark ? "#4F8FE0" : "#2C5FB3") > 40, (dark ? "dark" : "light") + " screen icon")
        }
    }
    function test_recently_used_is_grey() {
        var s = stage(false, { captures: [], nizhod: ok, recent: { camera: { name: "Firefox", quoted: false, until: 20000 } }, now: 5000 })
        verify(labels(s).indexOf("RECENTLY USED") >= 0)
        var row = rowItems(s)[0]
        compare(count(grabImage(s), row.x, row.y - 2, row.width, 26, "#17714A"), 0)
    }
    function test_unknown_is_an_inverted_chip_and_never_on() {
        for (var d = 0; d < 2; d++) {
            var dark = d === 1
            var s = stage(dark, { captures: [], nizhod: null, recent: ({}), now: 0 })
            var img = grabImage(s)
            var l = labels(s)
            compare(l.filter(function (t) { return t === "UNKNOWN" }).length, 2)
            verify(l.indexOf("ON") < 0, l.join())
            var chip = rowItems(s)[3]
            var fg = dark ? "#F2F2F0" : "#0A0A0A"
            // The chip's fill is the plain text colour: a block of it at the row's right edge.
            verify(count(img, chip.x + chip.width - 60, chip.y + 3, 56, 4, fg) > 56 * 4 * Math.pow(Screen.devicePixelRatio, 2) * 0.5, "chip fill")
        }
    }
    function test_a_choice_and_a_vpn_are_plain_text_without_a_chip() {
        var said = { ForcedPlaintext: "OFF HERE", VpnDns: "VPN'S DNS" }
        for (var state in said) {
            for (var d = 0; d < 2; d++) {
                var s = stage(d === 1, { captures: [], nizhod: { DnsStatus: state, Firewall: true, LastCheck: 1000 }, recent: ({}), now: 0 })
                var row = rowItems(s)[3], img = grabImage(s), on = rowItems(s)[4]
                verify(labels(s).indexOf(said[state]) >= 0 && labels(s).indexOf("UNKNOWN") < 0, labels(s).join())
                verify(!row.chip && !row.dim)
                compare(count(img, 0, 0, 400, 192, d ? "#F05A24" : "#C2410C"), 0)
                // Drawn like the ON of the row below: text on the tile, ending at the same edge, clear of its label.
                verify(count(img, row.x, row.y - 2, row.width, 24, d ? "#F2F2F0" : "#0A0A0A") > 60)
                var texts = row.children.filter(function (c) { return c.visible && c.text !== undefined })
                compare(texts.length, 2)
                verify(texts[0].supported && texts[1].supported)
                verify(texts[1].x >= texts[0].x + texts[0].implicitWidth + 8, "clear of the label: " + texts[1].x)
                fuzzyCompare(texts[1].x + texts[1].drawnW, row.width, 0.01)
                compare(on.chip, false)
            }
        }
    }
    function test_a_long_name_is_elided_and_stays_inside_the_tile() {
        var s = stage(false, { captures: [{ kind: "camera", name: "A Very Long Application Name Indeed", app_id: null, path: null, since: 0, source: "program" }],
                               nizhod: ok, recent: ({}), now: 0 })
        var img = grabImage(s), d = Screen.devicePixelRatio
        // Nothing of the text colour in the right padding (the last 20 px) or past the tile edge.
        compare(count(img, 400 - 20, 40, 20, 140, "#0A0A0A"), 0)
        compare(count(img, 400, 0, 12, 192, "#0A0A0A"), 0)
        verify(d > 0)
    }
    function test_the_exception_and_paused_captions() {
        var s = stage(false, { captures: [], nizhod: { DnsStatus: "Encrypted", Firewall: true, PhoneLinkAtHome: true, LastCheck: 1000 }, recent: ({}), now: 0 })
        var l = labels(s)
        verify(l.indexOf("ON · 1 EXCEPTION") >= 0 && l.indexOf("PRIVACY · HOME NETWORK") >= 0, l.join())
        s = stage(true, { captures: [], nizhod: { DnsStatus: "PausedForSignIn", Firewall: true, LastCheck: 1000 }, recent: ({}), now: 0 })
        l = labels(s)
        verify(l.indexOf("PAUSED") >= 0 && l.indexOf("PRIVACY · SIGN-IN PAGE") >= 0, l.join())
        s = stage(false, { captures: [], nizhod: { DnsStatus: "ServerUnreachable", Firewall: true, LastCheck: 1000 }, recent: ({}), now: 0 })
        verify(labels(s).indexOf("NOT REACHED") >= 0)
    }
    function test_the_screen_reader_name_lists_the_rows() {
        var s = stage(false)
        verify(s.tile.Accessible.name.indexOf("camera: none seen") >= 0, s.tile.Accessible.name)
    }
}
