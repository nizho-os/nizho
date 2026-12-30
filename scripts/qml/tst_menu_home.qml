import QtQuick
import QtTest
import "../../desktop/plasma-quicksettings/contents/ui" as M
import "../../desktop/plasma-quicksettings/contents/ui/parts" as P
import "../../desktop/plasma-quicksettings/contents/ui/backend" as B

// The menu's first view and the bar button (design 2026-12-23, B2), with the real adapters over stand-ins for
// Plasma's modules (scripts/qml/fakes, made-up values).
TestCase {
    id: test
    name: "MenuHome"
    when: windowShown
    width: 460
    height: 760
    visible: true

    // Plasma provides i18n to widgets; here the English text is used as it is.
    function i18n(text) {
        for (var i = 1; i < arguments.length; i++) text = text.replace("%" + i, arguments[i])
        return text
    }

    P.Theme { id: dark; dark: true }

    Component { id: netC; B.Network {} }
    Component { id: btC; B.Bluetooth {} }
    Component { id: soundC; B.Sound {} }
    Component { id: screenC; B.Brightness {} }
    Component { id: batteryC; B.Battery {} }
    Component { id: quietC; B.Quiet {} }
    Component { id: homeC; M.Home { t: dark; phone: "off"; notes: "2 new" } }
    Component { id: barC; M.BarButton { ink: "white"; warn: "orange"; focusColor: "green"; label: "Quick settings" } }
    Component { id: spyC; SignalSpy {} }

    // The Bluetooth and sound stand-ins are singletons: each test starts from the same state.
    function init() {
        var bt = createTemporaryObject(btC, test), snd = createTemporaryObject(soundC, test)
        bt.setOn(true)
        if (snd.muted) snd.toggleMute()
    }

    function make(extra) {
        var props = { net: createTemporaryObject(netC, test), bt: createTemporaryObject(btC, test),
                      sound: createTemporaryObject(soundC, test), screen: createTemporaryObject(screenC, test),
                      battery: createTemporaryObject(batteryC, test), quiet: createTemporaryObject(quietC, test) }
        for (var k in extra) props[k] = extra[k]
        var home = createTemporaryObject(homeC, test, props)
        waitForRendering(home)
        return home
    }

    function walk(item, visit) {
        for (var i = 0; i < item.children.length; i++) {
            var c = item.children[i]
            if (!c.visible) continue
            visit(c)
            walk(c, visit)
        }
    }
    function named(home, name) {
        var found = null
        walk(home, function (c) { if (c.objectName === name) found = c })
        return found
    }
    function texts(item) {
        var out = []
        walk(item, function (c) { if (typeof c.text === "string" && c.text !== "") out.push(c.text) })
        return out
    }
    function at(home, item) { var p = item.mapToItem(home, 0, 0); return [p.x, p.y, item.width, item.height] }

    function test_the_size_and_places_of_the_approved_still() {
        var home = make()
        compare(home.width, 440)
        tryCompare(home, "height", 383)
        compare(at(home, named(home, "wifi")), [16, 16, 200, 60])
        compare(at(home, named(home, "bluetooth")), [224, 16, 200, 60])
        compare(at(home, named(home, "quiet")), [16, 84, 200, 60])
        compare(at(home, named(home, "phone")), [224, 84, 200, 60])
        compare(at(home, named(home, "sound")), [16, 153, 408, 60])
        compare(at(home, named(home, "brightness")), [16, 213, 408, 60])
        compare(at(home, named(home, "notifications")), [16, 282, 200, 44])
        compare(at(home, named(home, "clipboard")), [224, 282, 200, 44])
        compare(at(home, named(home, "battery")), [16, 339, 270, 40])
        var lines = []
        walk(home, function (c) { if (c instanceof P.Line) lines.push(c.mapToItem(home, 0, 0).y) })
        compare(lines, [152, 273, 334])
    }

    function test_nothing_leaves_the_menu() {
        var home = make()
        walk(home, function (c) {
            // The frame's drawing is in device pixels and scaled back down, so its own size says nothing.
            if (c.width <= 0 || String(c).indexOf("Shape") >= 0) return
            var p = c.mapToItem(home, 0, 0)
            verify(p.x >= -0.5 && p.x + c.width * c.scale <= home.width + 0.5 && p.y >= -0.5 && p.y + c.height * c.scale <= home.height + 0.5,
                   c + " leaves the menu: " + p.x + "," + p.y + " " + c.width + "x" + c.height)
        })
    }

    function test_values_and_no_hotspot() {
        var home = make()
        var t = texts(home)
        var want = ["Wi-Fi", "Home-5G", "Bluetooth", "2 devices", "Do Not Disturb", "Phone link", "Speakers", "64%",
                    "Laptop screen", "55%", "Notifications", "2 new", "Clipboard", "72%", "About 3 h 10 min"]
        for (var i = 0; i < want.length; i++) verify(t.indexOf(want[i]) >= 0, "missing " + want[i] + " in " + t)
        for (var j = 0; j < t.length; j++) verify(t[j].toLowerCase().indexOf("hotspot") < 0, t[j])
    }

    function test_volume_above_100() {
        var home = make({}), row = named(home, "sound"), sink = home.sound.sink
        var before = sink.volume
        sink.volume = 85197                       // 130 %
        compare(row.percent, 130)
        compare(row.maximum, 130)
        compare(row.sliderItem.to, 130)
        compare(row.sliderItem.value, 130)
        sink.volume = before
        compare(row.maximum, 100)
        compare(row.sliderItem.value, 64)
    }

    function test_cable_without_a_wifi_card() {
        var home = make()
        home.net.devices.wirelessDeviceAvailable = false
        home.net.list.model.setProperty(0, "Type", 13)
        var tile = named(home, "wifi")
        compare(tile.title, "Cable")
        compare(tile.detail, "Connected")
        compare(tile.whole, true)
        var asked = createTemporaryObject(spyC, test, { target: home, signalName: "requested" })
        mouseClick(tile, 30, 30)
        compare(asked.signalArguments[0][0], "internet")
        compare(home.net.handler.calls.length, 0)      // it never cuts the connection
    }

    // What the pill in the bar says about the internet, here instead of the network's name.
    function test_the_first_tile_says_that_there_is_no_internet() {
        var home = make(), net = home.net, tile = named(home, "wifi")
        net.online.calm = net.online.sure = 20
        net.privacy.registered = net.online.watcher.registered = true
        function now(dns, connectivity, words) {
            net.nizhod.properties = { DnsStatus: dns }
            net.online.state.properties = { Connectivity: connectivity }
            wait(60)
            compare(tile.detail, words, dns + " " + connectivity)
            compare(tile.mainButton.Accessible.name, "Wi-Fi: " + words)
        }
        now("Encrypted", 4, "Home-5G")
        now("Offline", 3, "No internet")
        now("Encrypted", 2, "Sign-in needed")
        now("PausedForSignIn", 2, "Sign-in needed")
        now("ServerUnreachable", 3, "Home-5G")
        now("Offline", 0, "Home-5G")
        // Not connected, off and a computer with only a cable keep their words.
        net.list.model.setProperty(0, "ConnectionState", 0)
        now("Encrypted", 1, "Not connected")
        now("Offline", 3, "Not connected")
        net.enabled.wirelessEnabled = false
        now("Encrypted", 1, "Off")
        net.enabled.wirelessEnabled = true
        net.devices.wirelessDeviceAvailable = false
        net.list.model.setProperty(0, "Type", 13)
        net.list.model.setProperty(0, "ConnectionState", 2)
        compare(tile.title, "Cable")
        net.nizhod.properties = { DnsStatus: "Offline" }
        net.online.state.properties = { Connectivity: 3 }
        tryCompare(tile, "detail", "No internet", 1000)
        // nizhod stops: what it said before no longer counts.
        net.privacy.registered = false
        compare(tile.detail, "Connected")
    }

    function test_missing_hardware_says_so() {
        var home = make()
        home.net.devices.wirelessDeviceAvailable = false
        home.net.devices.wiredDeviceAvailable = false
        compare(named(home, "wifi").detail, "No adapter found")
        compare(named(home, "wifi").dim, true)
        var none = make({ net: null, bt: null, sound: null, screen: null, battery: null, quiet: null, phone: "unknown" })
        var t = texts(none)
        verify(t.indexOf("Unavailable") >= 0, t)
        compare(named(none, "battery"), null)
        verify(named(none, "allSettings") !== null)
        compare(named(none, "gear"), null)
        compare(named(none, "sound").percent, -1)
    }

    function test_no_battery_gives_settings_its_name_back() {
        var home = make()
        home.battery.model.hasInternalBatteries = false
        compare(named(home, "battery"), null)
        verify(texts(home).indexOf("All settings") >= 0)
        var asked = createTemporaryObject(spyC, test, { target: home, signalName: "requested" })
        mouseClick(named(home, "allSettings"))
        compare(asked.signalArguments[0][0], "settings")
    }

    function test_every_control_asks_for_its_own_thing() {
        var home = make()
        var asked = createTemporaryObject(spyC, test, { target: home, signalName: "requested" })
        var got = []
        home.requested.connect(function (what) { got.push(what) })
        var wifi = named(home, "wifi"), bt = named(home, "bluetooth")
        mouseClick(wifi.arrowButton)
        mouseClick(bt.arrowButton)
        mouseClick(named(home, "phone"), 30, 30)
        mouseClick(named(home, "sound").arrowButton)
        mouseClick(named(home, "brightness").arrowButton)
        var rest = ["notifications", "clipboard", "battery", "gear", "lock", "leave"]
        for (var i = 0; i < rest.length; i++) mouseClick(named(home, rest[i]))
        compare(got, ["wifi", "bluetooth", "phone", "sound", "display", "notifications", "clipboard", "battery", "settings", "lock", "leave"])
        mouseClick(wifi, 30, 30)
        compare(home.net.handler.calls, [false])
        mouseClick(bt, 30, 30)
        compare(home.bt.on, false)
        mouseClick(named(home, "quiet"), 30, 30)
        compare(home.quiet.on, true)
        compare(named(home, "quiet").detail, "On, until you turn it off")
        mouseClick(named(home, "sound").muteItem)
        compare(home.sound.muted, true)
    }

    function test_tab_goes_through_the_17_stops_in_order() {
        var home = make()
        var wifi = named(home, "wifi")
        wifi.mainButton.forceActiveFocus(Qt.TabFocusReason)
        var seen = [test.Window.window.activeFocusItem]
        for (var i = 0; i < 16; i++) {
            keyClick(Qt.Key_Tab)
            var now = test.Window.window.activeFocusItem
            verify(seen.indexOf(now) < 0, "came round early at stop " + (i + 2))
            seen.push(now)
        }
        compare(seen[1], wifi.arrowButton)
        compare(seen[6], named(home, "sound").muteItem)
        compare(seen[7], named(home, "sound").sliderItem)
        compare(seen[11], named(home, "notifications"))
        compare(seen[16], named(home, "leave"))
    }

    function test_capture_rows() {
        var home = make({ captures: [{ app_id: "org.example.Calls", kind: "camera", name: "Calls", path: null, since: 0, source: "portal" },
                                     { app_id: null, kind: "microphone", name: "Recorder", path: null, since: 0, source: "app" }] })
        var t = texts(home)
        verify(t.indexOf("Camera in use by Calls") >= 0, t)
        verify(t.indexOf("Microphone in use by Recorder") >= 0, t)
        verify(t.indexOf("Name given by the app") >= 0, t)
        tryCompare(home, "height", 383 + 44 + 56 + 6)
        home.capturesOpen = true
        waitForRendering(home)
        t = texts(home)
        verify(t.indexOf("App permissions") >= 0, t)
        verify(t.indexOf("Camera · org.example.Calls") >= 0, t)
        home.captures = []
        compare(home.capturesOpen, false)
        tryCompare(home, "height", 383)
    }

    function test_bar_button() {
        var net = createTemporaryObject(netC, test), snd = createTemporaryObject(soundC, test), bat = createTemporaryObject(batteryC, test)
        var bar = createTemporaryObject(barC, test, { net: net, sound: snd, battery: bat })
        waitForRendering(bar)
        compare(bar.height, 32)
        compare(named(bar, "network").name, "wifi-high")
        compare(named(bar, "sound").name, "speaker-high")
        compare(named(bar, "battery").name, "battery-high")
        compare(named(bar, "percent"), null)
        compare(named(bar, "caps"), null)
        var plain = bar.width
        bar.caps = true
        bar.layoutCode = "TA"
        waitForRendering(bar)
        verify(named(bar, "caps") !== null)
        verify(texts(bar).indexOf("TA") >= 0)
        verify(bar.width > plain)
        bat.model.percent = 14
        compare(named(bar, "percent").text, "14%")
        compare(named(bar, "battery").name, "battery-low")
        bat.model.state = 1
        compare(named(bar, "percent"), null)
        compare(named(bar, "battery").name, "battery-charging")
        bat.model.hasInternalBatteries = false
        compare(named(bar, "battery"), null)
        net.enabled.wirelessEnabled = false
        net.list.model.setProperty(0, "ConnectionState", 0)
        compare(named(bar, "network").name, "wifi-slash")
        net.list.model.setProperty(0, "Type", 13)
        net.list.model.setProperty(0, "ConnectionState", 2)
        compare(named(bar, "network").name, "network")
        snd.toggleMute()
        compare(named(bar, "sound").name, "speaker-x")
        snd.toggleMute()
    }
}
