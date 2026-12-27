import QtQuick
import QtTest
import "../qml/WidgetPx.js" as DotPx
import "../../desktop/plasma-dot-powermode/contents/ui/text.js" as T
import "../../desktop/plasma-dot-common"

TestCase {
    name: "DotLevels"
    width: 900
    height: 400
    when: windowShown
    visible: true

    readonly property color lit: "#00ff00"
    readonly property color dimmed: "#0000ff"
    readonly property color backdrop: "#ff00ff"

    function i18n(s) { return s }

    // A mock daemon: the profiles it reports, the active one, the profile last asked for.
    QtObject {
        id: daemon
        property var profiles: ["power-saver", "balanced", "performance"]
        property string activeProfile: "balanced"
        property bool inhibited: false
        property string asked: ""
        function setProfile(id) { asked = id }
    }

    Component {
        id: stageC
        Item {
            property alias lv: l
            width: DotPx.stage(160, Screen.devicePixelRatio); height: DotPx.stage(120, Screen.devicePixelRatio)
            Rectangle { anchors.fill: parent; color: "#ff00ff" }
            DotLevels {
                id: l; x: 8; y: 8
                columns: T.columns(daemon.profiles, daemon.activeProfile, daemon.inhibited, i18n)
                active: daemon.activeProfile
                fg: "#00ff00"; dim: "#0000ff"
                onPicked: function (id) { daemon.setProfile(id) }
            }
        }
    }

    function reset() {
        daemon.profiles = ["power-saver", "balanced", "performance"]
        daemon.activeProfile = "balanced"
        daemon.inhibited = false
        daemon.asked = ""
    }
    function make() {
        reset()
        var s = createTemporaryObject(stageC, this)
        verify(s)
        return s
    }
    // Centre of dot (column c in 0..2 of group g, row r from the top in 0..6), logical pixels.
    function cx(g, c) { return 8 + (g * 4 + c) * 12 + 4 }
    function cy(r) { return 8 + r * 12 + 4 }
    function at(img, x, y, c, what) {
        var p = DotPx.px(img, x, y, Screen.devicePixelRatio)
        verify(DotPx.same(p, c), what + ": got " + DotPx.text(p))
    }

    function test_size() {
        var s = make()
        compare(s.lv.width, 128)
        compare(s.lv.height, 80)
    }

    function test_only_the_active_column_is_lit_and_heights_are_3_5_7() {
        var s = make()
        waitForRendering(s)
        var img = grabImage(s)
        // Balanced (group 1) is lit, 5 high: rows 2..6.
        for (var r = 2; r < 7; r++) for (var c = 0; c < 3; c++) at(img, cx(1, c), cy(r), lit, "balanced r" + r)
        at(img, cx(1, 0), cy(1), backdrop, "above balanced")
        // Saver (group 0) is 3 high, unlit: rows 4..6.
        for (r = 4; r < 7; r++) at(img, cx(0, 1), cy(r), dimmed, "saver r" + r)
        at(img, cx(0, 1), cy(3), backdrop, "above saver")
        // Performance (group 2) is 7 high, unlit.
        for (r = 0; r < 7; r++) at(img, cx(2, 2), cy(r), dimmed, "performance r" + r)
        // The blank dot column between groups.
        at(img, cx(0, 2) + 12, cy(6), backdrop, "gap between columns")
    }

    function test_follows_the_daemon() {
        var s = make()
        daemon.activeProfile = "performance"
        waitForRendering(s)
        var img = grabImage(s)
        at(img, cx(2, 0), cy(0), lit, "performance lit")
        at(img, cx(1, 0), cy(2), dimmed, "balanced unlit")
    }

    function test_every_dot_edge_is_a_whole_device_pixel() {
        var s = make(), d = Screen.devicePixelRatio
        var found = 0
        function walk(item) {
            for (var i = 0; i < item.children.length; i++) {
                var ch = item.children[i]
                if (ch.radius !== undefined && ch.width < 20) {
                    found++
                    fuzzyCompare(ch.width * d, Math.round(ch.width * d), 0.0001)
                }
                walk(ch)
            }
        }
        waitForRendering(s)
        walk(s.lv)
        compare(found, 3 * (3 + 5 + 7))
    }

    function test_performance_hidden_when_daemon_says_unavailable() {
        var s = make()
        daemon.inhibited = true
        compare(s.lv.columns.length, 2)
        waitForRendering(s)
        at(grabImage(s), cx(2, 0), cy(0), backdrop, "no performance column")
    }

    function test_each_column_is_focusable_and_named() {
        var s = make()
        var cols = []
        for (var i = 0; i < s.lv.children.length; i++)
            if (s.lv.children[i].Accessible.role === Accessible.RadioButton) cols.push(s.lv.children[i])
        compare(cols.length, 3)
        compare(cols[0].Accessible.name, "Power saver")
        compare(cols[1].Accessible.name, "Balanced")
        compare(cols[2].Accessible.name, "Performance")
        compare(cols[1].Accessible.checked, true)
        compare(cols[0].Accessible.checked, false)
        for (i = 0; i < 3; i++) verify(cols[i].activeFocusOnTab)
    }

    function test_keyboard_and_click_set_the_profile() {
        var s = make()
        var cols = []
        for (var i = 0; i < s.lv.children.length; i++)
            if (s.lv.children[i].Accessible.role === Accessible.RadioButton) cols.push(s.lv.children[i])
        cols[2].forceActiveFocus()
        keyClick(Qt.Key_Space)
        compare(daemon.asked, "performance")
        cols[0].forceActiveFocus()
        keyClick(Qt.Key_Return)
        compare(daemon.asked, "power-saver")
        daemon.asked = ""
        mouseClick(s, 8 + 4 * 12 + 12, 8 + 40)   // inside balanced
        compare(daemon.asked, "balanced")
    }

    function test_disabled_ignores_input() {
        var s = make()
        s.lv.enabled = false
        for (var i = 0; i < s.lv.children.length; i++)
            if (s.lv.children[i].Accessible.role === Accessible.RadioButton) {
                verify(!s.lv.children[i].activeFocusOnTab)
                s.lv.children[i].forceActiveFocus()
                keyClick(Qt.Key_Space)
            }
        compare(daemon.asked, "")
    }

    function radios(s) {
        var cols = []
        for (var i = 0; i < s.lv.children.length; i++)
            if (s.lv.children[i].Accessible.role === Accessible.RadioButton) cols.push(s.lv.children[i])
        return cols
    }

    function test_arrow_keys_move_focus_and_wrap_without_picking() {
        var s = make(), cols = radios(s)
        cols[0].forceActiveFocus()
        keyClick(Qt.Key_Right); verify(cols[1].activeFocus, "right")
        keyClick(Qt.Key_Down); verify(cols[2].activeFocus, "down")
        keyClick(Qt.Key_Right); verify(cols[0].activeFocus, "right wraps to the first")
        keyClick(Qt.Key_Left); verify(cols[2].activeFocus, "left wraps to the last")
        keyClick(Qt.Key_Up); verify(cols[1].activeFocus, "up")
        keyClick(Qt.Key_Left); verify(cols[0].activeFocus, "left")
        compare(daemon.asked, "", "moving focus does not change the profile")
        keyClick(Qt.Key_Space)
        compare(daemon.asked, "power-saver")
    }

    function test_arrow_keys_with_one_column_stay_put() {
        var s = make()
        daemon.profiles = ["balanced"]
        var cols = radios(s)
        compare(cols.length, 1)
        cols[0].forceActiveFocus()
        keyClick(Qt.Key_Right)
        verify(cols[0].activeFocus)
    }
}
