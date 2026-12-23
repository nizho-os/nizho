import QtQuick
import QtTest
import "../../desktop/plasma-quicksettings/contents/ui" as M
import "../../desktop/plasma-quicksettings/contents/ui/parts" as P

// The Display page inside the menu, with the real adapter over stand-ins for Plasma's modules.
TestCase {
    id: test
    name: "MenuDisplay"
    when: windowShown
    width: 460
    height: 700
    visible: true

    function i18n(text) {
        for (var i = 1; i < arguments.length; i++) text = text.replace("%" + i, arguments[i])
        return text
    }

    P.Theme { id: light }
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
    function open() {
        var menu = createTemporaryObject(menuC, test)
        menu.open("display")
        waitForRendering(menu)
        return menu
    }

    function test_every_screen_and_the_keyboard_light() {
        var page = open().pageItem
        compare(all(page, "screen").map(function (s) { return s.title }), ["Laptop screen", "Thamarai 27"])
        compare(all(page, "keySlider")[0].percent, 2)
        compare(all(page, "keySlider")[0].maximum, 3)
        all(page, "keySlider")[0].moved(1)
        compare(page.src.keys.brightness, 1)
        page.src.keys.brightness = 2
    }

    function test_second_screen_and_night_light() {
        var menu = open(), page = menu.pageItem
        var asked = createTemporaryObject(spyC, test, { target: menu, signalName: "requested" })
        mouseClick(all(page, "second")[0], 40, 20)
        compare(asked.signalArguments[0][0], "screens")
        var night = all(page, "night")[0]
        compare(night.detail, "Warmer colours now")
        mouseClick(all(page, "nightSwitch")[0])
        compare(night.detail, "Paused")
        mouseClick(all(page, "nightSwitch")[0])
        page.src.night.properties = { enabled: false, running: false }
        compare(night.detail, "Not turned on. Opens Settings.")
        mouseClick(night, 40, 20)
        compare(asked.signalArguments[1][0], "nightlight")
    }
}
