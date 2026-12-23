import QtQuick
import QtTest
import "../../desktop/plasma-quicksettings/contents/ui" as M
import "../../desktop/plasma-quicksettings/contents/ui/parts" as P
import "../../desktop/plasma-quicksettings/contents/ui/backend" as B

// The Wi-Fi page inside the menu, with the real adapters over stand-ins for Plasma's modules.
TestCase {
    id: test
    name: "MenuWifi"
    when: windowShown
    width: 460
    height: 900
    visible: true

    function i18n(text) {
        for (var i = 1; i < arguments.length; i++) text = text.replace("%" + i, arguments[i])
        return text
    }

    P.Theme { id: light }
    Component { id: netC; B.Network {} }
    Component { id: menuC; M.Menu { t: light; animate: false } }
    Component { id: spyC; SignalSpy {} }

    function walk(item, visit) {
        for (var i = 0; i < item.children.length; i++) {
            var c = item.children[i]
            if (!c.visible) continue
            visit(c)
            walk(c, visit)
        }
    }
    function all(item, name) {
        var found = []
        walk(item, function (c) { if (c.objectName === name) found.push(c) })
        return found
    }
    function one(item, name) { return all(item, name)[0] || null }
    function texts(item) {
        var out = []
        walk(item, function (c) {
            if (typeof c.text === "string" && c.text !== "") out.push(c.text)
            if (typeof c.title === "string" && c.title !== "") out.push(c.title)
        })
        return out
    }
    function calls(page) { return JSON.stringify(page.src.handler.calls) }

    function open(extra) {
        var props = { net: createTemporaryObject(netC, test) }
        for (var k in extra) props[k] = extra[k]
        var menu = createTemporaryObject(menuC, test, props)
        menu.open("wifi")
        waitForRendering(menu)
        verify(menu.pageItem !== null)
        return menu
    }

    function test_lists_and_no_hotspot() {
        var menu = open(), page = menu.pageItem
        compare(menu.width, 440)
        compare(all(page, "current").map(function (r) { return r.title }), ["Kaveri-5G"])
        compare(all(page, "other").map(function (r) { return r.title }), ["Kaveri-Guest", "Nila-Home", "Corner Bakery", "Vaigai Street 14"])
        var t = texts(menu)
        verify(t.indexOf("Office VPN") >= 0, t)
        verify(t.indexOf("Airplane mode") >= 0, t)
        verify(t.indexOf("Internet settings") >= 0, t)
        for (var i = 0; i < t.length; i++) verify(t[i].toLowerCase().indexOf("hotspot") < 0, t[i])
        tryCompare(menu, "height", page.implicitHeight)
    }

    function test_the_page_fits_a_short_screen_and_scrolls() {
        var menu = open({ maxHeight: 400 })
        tryCompare(menu, "height", 400)
        compare(one(menu.pageItem, "settingsLink").y, 352)
    }

    function test_saved_open_and_new_networks() {
        var menu = open(), page = menu.pageItem
        var rows = all(page, "other")
        rows[0].clicked()                                   // saved
        rows[2].clicked()                                   // no password
        compare(calls(page), JSON.stringify([["activate", "/c/2"], ["join", "/ap/Corner Bakery", ""]]))
        page.src.handler.calls = []
        rows[1].clicked()                                   // asks for the password
        compare(page.openName, "Nila-Home")
        waitForRendering(menu)
        var field = one(page, "password")
        compare(field.echoMode, TextInput.Password)
        verify(field.inputMethodHints & Qt.ImhSensitiveData)
        verify(field.inputMethodHints & Qt.ImhHiddenText)
        verify(field.activeFocus)
        field.text = "abcd"
        keyClick(Qt.Key_Return)
        compare(calls(page), "[]")                          // too short to be a Wi-Fi password
        field.text = "made-up-pass"
        keyClick(Qt.Key_Return)
        compare(calls(page), JSON.stringify([["join", "/ap/Nila-Home", "made-up-pass"]]))
        compare(page.openName, "")
        compare(field.text, "")
        page.src.handler.connectionActivationFailed("", "")
        compare(rows[1].detail, "Could not connect")
    }

    function test_details_disconnect_and_forget_asks_first() {
        var menu = open(), page = menu.pageItem
        mouseClick(one(page, "expand"))
        waitForRendering(menu)
        var t = texts(page)
        verify(t.indexOf("Strong") >= 0, t)
        verify(t.indexOf("192.168.1.24") >= 0, t)
        var forget = one(page, "forget")
        mouseClick(forget)
        compare(calls(page), "[]")
        compare(forget.text, "Forget this network?")
        mouseClick(forget)
        compare(calls(page), JSON.stringify([["forget", "/c/1"]]))
    }

    function test_share_shows_a_code_and_forgets_it_on_back() {
        var menu = open(), page = menu.pageItem
        mouseClick(one(page, "share"))
        waitForRendering(menu)
        compare(page.title, "Share this Wi-Fi")
        compare(page.src.code, "WIFI:S:Kaveri-5G;;")
        compare(all(page, "other").length, 0)
        menu.back()
        compare(menu.page, "")
    }

    function test_switches_and_the_settings_link() {
        var menu = open(), page = menu.pageItem
        var asked = createTemporaryObject(spyC, test, { target: menu, signalName: "requested" })
        mouseClick(one(page, "settingsLink"))
        compare(asked.signalArguments[0][0], "address:Wi-Fi")
        mouseClick(one(menu, "wifiSwitch"))
        compare(menu.net.handler.calls, [false])
        menu.net.enabled.wirelessEnabled = false
        waitForRendering(menu)
        verify(texts(page).indexOf("Wi-Fi is off. Turn it on to see networks.") >= 0)
        compare(all(page, "other").length, 0)
    }

    function test_cable_without_a_wifi_card() {
        var net = createTemporaryObject(netC, test)
        net.devices.wirelessDeviceAvailable = false
        var menu = open({ net: net })
        compare(menu.pageItem.title, "Cable")
        verify(texts(menu.pageItem).indexOf("No Wi-Fi card found") >= 0)
        compare(one(menu, "wifiSwitch"), null)
    }

    function test_back_and_escape_return_to_the_first_view() {
        var menu = open()
        compare(menu.page, "wifi")
        menu.pageItem.backButton.forceActiveFocus()
        keyClick(Qt.Key_Escape)
        compare(menu.page, "")
        tryCompare(menu, "height", menu.homeItem.implicitHeight)
    }

    function test_the_page_slides_in_and_is_unloaded_after_sliding_out() {
        var menu = open({ animate: true })
        var holder = menu.pageItem.parent
        tryCompare(holder, "x", 0, 2000)
        menu.back()
        verify(menu.pageItem !== null)                      // still there while it slides
        tryCompare(holder, "x", 440, 2000)
        tryCompare(menu, "pageItem", null, 2000)
        compare(menu.homeItem.x, 0)
    }
}
