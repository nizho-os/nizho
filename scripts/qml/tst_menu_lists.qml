import QtQuick
import QtTest
import "../../desktop/plasma-quicksettings/contents/ui" as M
import "../../desktop/plasma-quicksettings/contents/ui/parts" as P
import "../../desktop/plasma-quicksettings/contents/ui/backend" as B

// The Notifications and Clipboard pages inside the menu, with the real adapters over stand-ins.
TestCase {
    id: test
    name: "MenuLists"
    when: windowShown
    width: 460
    height: 800
    visible: true

    function i18n(text) {
        for (var i = 1; i < arguments.length; i++) text = text.replace("%" + i, arguments[i])
        return text
    }

    P.Theme { id: light }
    Component { id: notesC; B.Notes {} }
    Component { id: clipsC; B.Clipboard {} }
    Component { id: quietC; B.Quiet {} }
    Component { id: menuC; M.Menu { t: light; animate: false; clock: function (d) { return "at " + d.getHours() } } }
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
    function make() {
        var menu = createTemporaryObject(menuC, test, { notes: createTemporaryObject(notesC, test),
            clips: createTemporaryObject(clipsC, test), quiet: createTemporaryObject(quietC, test) })
        waitForRendering(menu)
        return menu
    }
    function open(name) {
        var menu = make()
        menu.open(name)
        wait(30)
        return menu
    }

    function test_the_count_shows_until_the_list_is_opened() {
        var menu = make()
        verify(words(menu.homeItem).indexOf("2 new") >= 0, words(menu.homeItem).join("|"))
        menu.open("notifications")
        compare(menu.notes.unread, 0)
        menu.back()
        verify(words(menu.homeItem).indexOf("2 new") < 0)
    }

    function test_notifications() {
        var menu = open("notifications"), page = menu.pageItem
        var rows = all(page, "note")
        compare(rows.length, 2)
        compare(rows[0].title, "Screenshot saved")
        compare(rows[0].detail, "Spectacle, at 18")
        verify(rows[0].pressable)
        verify(!rows[1].pressable)
        // What an app sends is text, on one line; an address is never taken as an icon.
        compare(rows[1].title, "<img src=\"http://example.invalid/x\"> second line")
        compare(rows[1].iconName, "bell")
        compare(rows[1].appIcon, undefined)
        mouseClick(rows[0], 100, 20)
        compare(menu.notes.model.invoked, 0)

        var quiet = all(page, "quietSwitch")[0]
        compare(quiet.on, false)
        mouseClick(quiet)
        verify(menu.quiet.on)
        compare(quiet.on, true)          // what the switch draws and tells a screen reader
        compare(quiet.Accessible.checked, true)

        var clear = all(page, "clearAll")[0]
        mouseClick(clear)
        compare(menu.notes.model.cleared, 2)
        compare(all(page, "note").length, 0)
        verify(words(page).indexOf("No notifications.") >= 0)
        verify(!clear.visible)
    }

    function test_clipboard() {
        var menu = open("clipboard"), page = menu.pageItem
        var rows = all(page, "clip")
        compare(rows.map(function (r) { return r.title }), ["Meet at 5, platform 2", "https://docs.fedoraproject.org", "Picture, 1440 x 900"])
        compare(rows.map(function (r) { return r.iconName }), ["clipboard-text", "clipboard-text", "image"])
        compare(rows.map(function (r) { return r.checked }), [true, false, false])
        mouseClick(rows[1], 100, 20)
        wait(30)
        compare(all(page, "clip")[0].title, "https://docs.fedoraproject.org")
        verify(all(page, "clip")[0].checked)

        var spy = createTemporaryObject(spyC, test, { target: menu, signalName: "requested" })
        mouseClick(all(page, "settingsLink")[0])
        compare(spy.signalArguments[0][0], "address:Clipboard")

        mouseClick(all(page, "clearAll")[0])
        compare(all(page, "clip").length, 0)
        verify(words(page).indexOf("The clipboard history is empty.") >= 0)
    }

    function test_without_the_modules_they_say_so() {
        var menu = createTemporaryObject(menuC, test)
        menu.open("notifications")
        wait(30)
        verify(words(menu.pageItem).indexOf("Unavailable") >= 0)
        menu.back()
        menu.open("clipboard")
        wait(30)
        verify(words(menu.pageItem).indexOf("Unavailable") >= 0)
    }
}
