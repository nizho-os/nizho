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
    }

    // On for good and off for good, as the desktop widget and Settings do it; never a pause, never KDE's page.
    function test_night_light() {
        var menu = open(), page = menu.pageItem, night = all(page, "night")[0], data = page.src.nightLight
        var watch = Array.from(data.resources).find(function (r) { return r.watchedService === "org.kde.KWin" })
        var props = Array.from(data.resources).find(function (r) { return r.iface === "org.kde.KWin.NightLight" })
        var runner = Array.from(data.children).find(function (r) { return !!r.shellRun })
        var asked = createTemporaryObject(spyC, test, { target: menu, signalName: "requested" })
        function kwin(on) { props.properties = { available: true, enabled: on, inhibited: false } }
        function ran() { return Object.keys(runner.pending) }
        compare(night.detail, "Unavailable")
        compare(all(page, "nightSwitch").length, 0)
        props.properties = { available: true, enabled: false, inhibited: false }
        watch.registered = true
        compare(night.detail, "Off")
        var knob = all(page, "nightSwitch")[0]
        verify(!knob.on)
        waitForRendering(menu)
        mouseClick(knob)
        compare(ran().length, 1)
        verify(ran()[0].indexOf("--key Active true") > 0 && ran()[0].indexOf("SunsetStart 20:00:00") > 0, ran()[0])
        kwin(true)
        verify(knob.on)
        compare(night.detail, "Warmer colours now")
        page.src.night.properties = { enabled: true, running: false }
        compare(night.detail, "On. Starts on its schedule.")
        mouseClick(knob)
        verify(ran().some(function (c) { return c.indexOf("--key Active false") > 0 }))
        kwin(false)
        compare(night.detail, "Off")
        mouseClick(night, 40, 20)
        compare(asked.count, 0)
    }
}
