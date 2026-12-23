import QtQuick
import QtTest
import "../../desktop/plasma-quicksettings/contents/ui" as M
import "../../desktop/plasma-quicksettings/contents/ui/parts" as P

// The Sound page inside the menu, with the real adapter over a stand-in for Plasma's volume module.
TestCase {
    id: test
    name: "MenuSound"
    when: windowShown
    width: 460
    height: 900
    visible: true

    function i18n(text) {
        for (var i = 1; i < arguments.length; i++) text = text.replace("%" + i, arguments[i])
        return text
    }

    P.Theme { id: light }
    Component { id: menuC; M.Menu { t: light; animate: false } }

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
        menu.open("sound")
        waitForRendering(menu)
        return menu.pageItem
    }

    function test_outputs_inputs_and_apps() {
        var page = open()
        compare(all(page, "output").map(function (r) { return r.title }), ["Speakers", "Mullai Buds", "Thamarai 27 monitor"])
        compare(all(page, "output").map(function (r) { return r.checked }), [true, false, false])
        compare(all(page, "input").map(function (r) { return r.title }), ["Laptop microphone"])
        compare(all(page, "app").map(function (r) { return r.title }), ["Elisa", "Dragon Player"])
        compare(all(page, "volume")[0].percent, 64)
        compare(all(page, "micVolume")[0].percent, 80)
    }

    function test_choose_mute_and_change() {
        var page = open()
        var rows = all(page, "output")
        rows[1].clicked()
        compare(rows[1].device["default"], true)
        var volume = all(page, "volume")[0]
        mouseClick(volume.muteItem)
        compare(page.src.sink.muted, true)
        volume.moved(30)
        compare(page.src.sink.volume, 19661)
        compare(page.src.sink.muted, false)
        volume.moved(64)
    }

    function test_louder_than_100_is_off_until_asked_for() {
        var page = open()
        compare(all(page, "volume")[0].maximum, 100)
        mouseClick(all(page, "louderSwitch")[0])
        compare(page.src.config.saved, 1)
        compare(all(page, "volume")[0].maximum, 150)
    }
}
