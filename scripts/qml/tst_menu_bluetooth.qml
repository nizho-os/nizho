import QtQuick
import QtTest
import "../../desktop/plasma-quicksettings/contents/ui" as M
import "../../desktop/plasma-quicksettings/contents/ui/parts" as P
import "../../desktop/plasma-quicksettings/contents/ui/backend" as B

// The Bluetooth page inside the menu, with the real adapters over stand-ins for Plasma's modules.
TestCase {
    id: test
    name: "MenuBluetooth"
    when: windowShown
    width: 460
    height: 700
    visible: true

    function i18n(text) {
        for (var i = 1; i < arguments.length; i++) text = text.replace("%" + i, arguments[i])
        return text
    }

    P.Theme { id: light }
    Component { id: btC; B.Bluetooth {} }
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
    function words(item) {
        var out = []
        walk(item, function (c) {
            if (typeof c.text === "string" && c.text !== "") out.push(c.text)
            if (typeof c.title === "string" && c.title !== "") out.push(c.title)
        })
        return out
    }

    function init() { createTemporaryObject(btC, test).setOn(true) }
    function open() {
        var menu = createTemporaryObject(menuC, test, { bt: createTemporaryObject(btC, test) })
        menu.open("bluetooth")
        waitForRendering(menu)
        return menu
    }

    function test_connected_and_paired_but_no_stranger() {
        var page = open().pageItem, t = words(page)
        var want = ["Connected", "Mullai Buds", "Headphones. Battery 80%", "Kurinji Mouse", "Mouse. Battery 45%",
                    "Paired, not connected", "Marutham phone", "Neithal Keyboard", "Pair a new device", "Bluetooth settings"]
        for (var i = 0; i < want.length; i++) verify(t.indexOf(want[i]) >= 0, "missing " + want[i] + " in " + t)
        compare(t.indexOf("Somebody's speaker"), -1)
        compare(all(page, "connect").map(function (b) { return b.text }), ["Disconnect", "Disconnect", "Connect", "Connect"])
        compare(all(page, "send").length, 1)
    }

    function test_buttons_ask_the_device_or_the_shell() {
        var menu = open(), page = menu.pageItem
        var asked = createTemporaryObject(spyC, test, { target: menu, signalName: "requested" })
        var buttons = all(page, "connect")
        mouseClick(buttons[0])
        compare(JSON.stringify(page.src.devices[0].calls), '["disconnect"]')
        mouseClick(buttons[2])
        compare(JSON.stringify(page.src.devices[2].calls), '["connect"]')
        compare(buttons[2].enabled, false)
        mouseClick(all(page, "send")[0])
        compare(asked.signalArguments[0][0], "send:/org/bluez/hci0/dev_00_11_22_33_44_55")
        mouseClick(all(page, "pair")[0], 20, 20)
        compare(asked.signalArguments[1][0], "pair")
    }

    function test_only_a_bluez_path_is_ever_sent_on() {
        var page = open().pageItem
        compare(page.src.sendTarget({ ubi: "/org/bluez/hci0/dev_00_11; reboot" }), "")
        compare(page.src.sendTarget({ ubi: "$(reboot)" }), "")
    }

    function test_off_shows_no_devices() {
        var page = open().pageItem
        mouseClick(all(page, "bluetoothSwitch")[0])
        waitForRendering(page)
        var t = words(page)
        compare(t.indexOf("Mullai Buds"), -1)
        compare(t.indexOf("Pair a new device"), -1)
        verify(t.join(" ").indexOf("Bluetooth is off") >= 0, t)
    }
}
