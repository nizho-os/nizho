import QtQuick
import QtTest
import "../../desktop/plasma-quicksettings/contents/ui" as M
import "../../desktop/plasma-quicksettings/contents/ui/parts" as P
import "../../desktop/plasma-quicksettings/contents/ui/backend" as B

// The Battery page inside the menu, with the real adapters over stand-ins for Plasma's modules.
TestCase {
    id: test
    name: "MenuBattery"
    when: windowShown
    width: 460
    height: 800
    visible: true

    function i18n(text) {
        for (var i = 1; i < arguments.length; i++) text = text.replace("%" + i, arguments[i])
        return text
    }

    P.Theme { id: light }
    Component { id: batteryC; B.Battery {} }
    Component { id: menuC; M.Menu { t: light; animate: false } }
    Component { id: barC; M.BarButton { ink: "white"; warn: "orange"; focusColor: "green"; label: "Quick settings" } }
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
    function open() {
        var menu = createTemporaryObject(menuC, test, { battery: createTemporaryObject(batteryC, test) })
        menu.open("battery")
        waitForRendering(menu)
        return menu
    }

    function test_what_it_shows() {
        var t = words(open().pageItem)
        var want = ["72%", "About 3 h 10 min left", "Power mode", "Save power", "Balanced", "Performance",
                    "Dragon Player", "Playing a video", "Keep awake", "Other batteries", "Mullai Buds", "Kurinji Mouse",
                    "Show the percentage in the top bar", "Battery settings"]
        for (var i = 0; i < want.length; i++) verify(t.indexOf(want[i]) >= 0, "missing " + want[i] + " in " + t)
    }

    function test_not_charging_is_said_only_with_the_charger_connected() {
        var menu = open(), page = menu.pageItem
        verify(words(page).join(" ").indexOf("ot charging") < 0)
        menu.battery.model.pluggedIn = true
        verify(words(page).indexOf("Not charging") >= 0)
        menu.battery.model.pluggedIn = false
    }

    function test_modes_awake_and_percentage() {
        var menu = open(), page = menu.pageItem
        var modes = all(page, "modes")[0]
        modes.picked("power-saver")
        compare(page.src.profile, "power-saver")
        page.src.setProfile("balanced")
        mouseClick(all(page, "letSleep")[0])
        compare(JSON.stringify(page.src.awake.calls), '[["org.kde.dragonplayer","Playing a video",false]]')
        mouseClick(all(page, "keepAwake")[0])
        compare(page.src.keptAwake, true)
        var spy = createTemporaryObject(spyC, test, { target: menu, signalName: "percentWanted" })
        mouseClick(all(page, "percentSwitch")[0])
        compare(spy.signalArguments[0][0], true)
    }

    function test_the_bar_shows_the_number_when_asked() {
        var bar = createTemporaryObject(barC, test, { battery: createTemporaryObject(batteryC, test) })
        waitForRendering(bar)
        compare(all(bar, "percent").length, 0)
        bar.showPercent = true
        compare(all(bar, "percent")[0].text, "72%")
    }
}
