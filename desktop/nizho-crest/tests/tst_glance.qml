import QtQuick
import QtTest
import "../qml/looks/nizho"

// The tab after a push while nothing plays. The readers of the menu are the real ones, Plasma's parts under them
// are stand-ins (scripts/qml/fakes).
TestCase {
    id: tc
    name: "Glance"
    visible: true
    when: windowShown
    width: 320; height: 60

    Look { id: lk }
    QtObject {
        id: stand
        readonly property var look: lk
        readonly property var geo: lk.geoFor(1920)
        property real dpr: 1
        property int dots: 0
        readonly property var host: ({ menuDir: Qt.resolvedUrl("../../plasma-quicksettings/contents/ui") })
    }
    Component { id: tabC; Glance { shell: stand } }
    property var tab
    property var sys

    function init() {
        stand.dpr = 1; stand.dots = 0
        tab = createTemporaryObject(tabC, tc)
        sys = find(tab, function (c) { return c.batteryIcon !== undefined })[0]
    }
    function find(item, test, out) {
        out = out || []
        for (var i = 0; i < item.children.length; i++) { var c = item.children[i]; if (test(c)) out.push(c); find(c, test, out) }
        return out
    }
    function words() { return find(tab, function (c) { return c.textFormat !== undefined && c.visible && c.text !== "" }) }
    function icons() { return find(tab, function (c) { return c.path !== undefined && c.size !== undefined && c.visible }) }
    function at(c) { return c.mapToItem(tab, 0, 0).x }

    function test_what_it_shows() {
        verify(sys.hasNetwork && sys.hasSound && sys.hasBattery, "the stand-ins have all three")
        var list = words()
        compare(list.length, 3)
        compare(list[0].text, new Date().toLocaleTimeString(Qt.locale(), Locale.ShortFormat))
        compare(at(list[0]), 16); compare(list[0].font.pixelSize, 14)
        compare(list[2].text, sys.battery.percent + "%"); compare(at(list[2]), 253)
        compare(icons().map(function (i) { return at(i) + " " + i.size }).join(), "176 16,202 16,228 18")
        verify(icons().every(function (i) { return i.path !== "" }))
        verify(list.every(function (t) { return t.y >= 0 && t.y + t.height <= 32 && t.textFormat === Text.PlainText }))
        verify(/ percent/.test(tab.Accessible.name) && tab.Accessible.name.indexOf(new Date().toLocaleDateString(Qt.locale(), "dddd")) > 0, tab.Accessible.name)
    }
    // Qt never lets go of QML made from a text: one for all tabs and pages, not one for each opening
    function test_the_menu_file_is_read_once() {
        var other = createTemporaryObject(tabC, tc)
        var menu = find(other, function (c) { return c.batteryIcon !== undefined })[0].menu
        verify(menu && menu === sys.menu)
    }
    // the tab is on every screen, also the ones other people see
    function test_no_network_name() {
        verify(sys.net.wifiName !== "")
        verify((tab.Accessible.name + words().map(function (t) { return t.text }).join()).indexOf(sys.net.wifiName) < 0)
    }
    function test_parts_that_are_missing() {
        sys.battery.model.hasInternalBatteries = false
        compare(icons().map(at).join(), "240,266"); compare(words().length, 2)
        sys.battery.model.hasInternalBatteries = true
        // no menu on this computer: time and date alone
        tab = createTemporaryObject(tabC, tc, { shell: { look: lk, geo: stand.geo, dpr: 1, dots: 0, host: {} } })
        compare(icons().length, 0); compare(words().length, 2)
    }
    function test_clear_of_the_dots() {
        var date = words()[1], end = at(date) + date.width
        verify(end <= 166, "before the icons: " + end)
        for (var n = 1; n <= 3; n++) {
            stand.dots = n
            var limit = 150 - (14 * n - 6) / 2 - 12
            compare(date.visible, end <= limit, n + " dots")
            verify(at(words()[0]) + words()[0].width <= limit)
        }
    }
    function test_whole_pixels() {
        [1, 1.25, 1.5, 1.75, 2].forEach(function (k) {
            stand.dpr = k
            words().concat(icons()).forEach(function (c) {
                var v = c.mapToItem(tab, 0, 0)
                verify(Math.abs(v.x * k - Math.round(v.x * k)) < 1e-6 && Math.abs(v.y * k - Math.round(v.y * k)) < 1e-6, k + ": " + v)
            })
        })
    }
    function test_low_battery() {
        var m = sys.battery.model, pct = words()[2]
        m.percent = 21
        compare(pct.color, lk.ink); verify(!sys.low)
        m.percent = 18
        compare(pct.text, "18%"); compare(pct.color, lk.warn); compare(pct.font.weight, Font.DemiBold)
        compare(icons()[2].color, lk.warn); verify(icons()[2].path !== "")
        verify(tab.Accessible.name.indexOf("battery low, 18 percent") > 0, tab.Accessible.name)
        m.percent = 7; verify(icons()[2].path !== "")
        m.pluggedIn = true; compare(pct.color, lk.ink)
        m.pluggedIn = false; m.percent = 72
    }
}
