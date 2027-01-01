import QtQuick
import QtTest
import "../../desktop/plasma-quicksettings/contents/ui" as M
import "../../desktop/plasma-quicksettings/contents/ui/parts" as P
import "../../desktop/plasma-quicksettings/contents/ui/backend" as B
import "../../desktop/plasma-quicksettings/contents/ui/MenuText.js" as Text
import org.kde.plasma.networkmanagement as Fake
import org.kde.plasma.workspace.dbus as FakeBus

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

    function names(page) { return all(page, "network").map(function (r) { return r.title }) }
    function first(page, name) { return all(page, "network").filter(function (r) { return r.name === name })[0] }
    function low(item, menu) { return item.mapToItem(menu, 0, item.height).y }
    function add(list, name, how) {
        list.append(Object.assign({ ItemUniqueName: name, Ssid: name, ConnectionState: 0, Type: 14, ItemType: 2, SecurityType: 7, Signal: 60,
                                    ConnectionPath: "", DevicePath: "/dev/0", SpecificPath: "/ap/" + name, RxBytes: 0, TxBytes: 0,
                                    ConnectionDetailsModel: list.details(14) }, how || {}))
    }

    function test_yours_first() {
        var menu = open(), page = menu.pageItem
        compare(menu.width, 440)
        compare(all(page, "current").map(function (r) { return r.title }), ["Home-5G"])
        compare(names(page), ["Home-Guest"])
        compare(one(page, "savedHeading").text, "Saved")
        compare(one(page, "others").title, "Other networks")
        compare(one(page, "others").value, "3")
        var t = texts(menu)
        verify(t.indexOf("Office VPN") >= 0, t)
        verify(t.indexOf("Airplane mode") >= 0, t)
        verify(t.indexOf("Wi-Fi settings") >= 0, t)
        for (var i = 0; i < t.length; i++) verify(t[i].toLowerCase().indexOf("hotspot") < 0, t[i])
        // As drawn: header 56, in use 56, heading 36, rows of 40, lines with 7 or 8 px around them, 44, footer 49.
        compare(page.implicitHeight, 56 + 56 + 36 + 40 + 15 + 40 + 16 + 2 * 44 + 7 + 49)
        tryCompare(menu, "height", page.implicitHeight)
        // What stands on the right stands in one line.
        compare(one(page, "expand").mapToItem(page, 20, 0).x, 416)
        compare(one(page, "share").mapToItem(page, one(page, "share").width, 0).x, 394)
    }

    function test_the_others_have_a_page_with_a_way_back() {
        var menu = open(), page = menu.pageItem
        mouseClick(one(page, "others"))
        waitForRendering(menu)
        compare(page.title, "Other networks")
        compare(names(page), ["Nila-Home", "Corner Bakery", "Vaigai Street 14"])
        compare(all(page, "network").map(function (r) { return r.value }), ["", "No password", ""])
        compare(all(page, "network").map(function (r) { return r.Accessible.name }),
                ["Nila-Home. Needs a password", "Corner Bakery. No password", "Vaigai Street 14. Needs a password"])
        compare(one(menu, "wifiSwitch"), null)
        compare(all(page, "airplane").length + all(page, "vpn").length + all(page, "current").length, 0)
        compare(one(page, "settingsLink").label, "Hidden network")
        var asked = createTemporaryObject(spyC, test, { target: menu, signalName: "requested" })
        mouseClick(one(page, "settingsLink"))
        compare(asked.signalArguments[0][0], "address:Wi-Fi/hidden")
        page.backButton.clicked()
        compare(menu.page, "wifi")
        compare(page.title, "Wi-Fi")
        page.backButton.clicked()
        compare(menu.page, "")
    }

    function test_not_connected_and_nothing_saved() {
        var menu = open(), page = menu.pageItem, list = page.src.networks
        list.remove(0); list.remove(0)
        add(list, "Strong one", { Signal: 99 })
        tryCompare(page, "nowhere", true)
        waitForRendering(menu)
        verify(texts(page).indexOf("Nearby") >= 0)
        compare(names(page), ["Nila-Home", "Corner Bakery", "Strong one"])
        compare(one(page, "others").value, "1")
        compare(one(page, "savedHeading"), null)
        // The three stay the same while the others are open, however the signals change.
        mouseClick(one(page, "others"))
        compare(names(page), ["Vaigai Street 14"])
        list.setProperty(2, "Signal", 100)
        wait(50)
        compare(names(page), ["Vaigai Street 14"])
        menu.back()
        tryVerify(function () { return names(page).indexOf("Vaigai Street 14") >= 0 })
        // The password is asked for right here.
        first(page, "Nila-Home").clicked()
        compare(page.openName, "Nila-Home")
        verify(one(page, "password").activeFocus)
    }

    function test_the_page_fits_a_short_screen_and_scrolls() {
        var menu = open({ maxHeight: 480 }), page = menu.pageItem
        many(page.src.networks, 5, { ConnectionPath: "/c/m" })
        tryCompare(menu, "height", 480)
        compare(one(page, "settingsLink").y, 432)
        verify(one(page, "list").interactive)
        compare(low(one(page, "airplane"), menu), 480 - 49 - 7)
        // Too short even for the rows below the list: they scroll as well, and nothing covers anything.
        menu.maxHeight = 300
        tryCompare(menu, "height", 300)
        var list = one(page, "list")
        verify(list.height >= 0 && list.y + list.height <= 300 - 49)
        for (var i = 0; i < 12; i++) keyClick(Qt.Key_Tab)
        verify(low(one(page, "settingsLink"), menu) <= 300)
    }

    function many(list, count, how) {
        for (var i = 1; i <= count; i++) add(list, "Made up " + i, Object.assign({ Signal: 60 - i }, how))
    }
    function test_the_menu_ends_above_the_edge_of_the_screen_data() {
        return [{ tag: "1366x768, bar 48", screen: 768, bar: 48 }, { tag: "1920x1080, bar 48", screen: 1080, bar: 48 },
                { tag: "1366x768, bar 36", screen: 768, bar: 36 }]
    }
    function test_the_menu_ends_above_the_edge_of_the_screen(data) {
        var menu = open({ maxHeight: Text.tallest(data.screen, data.bar) }), page = menu.pageItem
        many(page.src.networks, 20)
        mouseClick(one(page, "others"))
        tryVerify(function () { return all(page, "network").length === 23 })
        waitForRendering(menu)
        verify(data.bar + menu.height <= data.screen - 24, data.bar + " + " + menu.height)
        var list = one(page, "list"), link = one(page, "settingsLink")
        compare(low(link, menu), menu.height - 1)
        if (list.interactive) compare((list.height - 8) % 40, 0)            // no row is cut in the middle
        var y = link.y
        list.contentY = list.contentHeight - list.height
        compare(link.y, y)

        // Twenty saved ones and all details: the list between the network in use and "Other networks" scrolls.
        menu.back()
        many(page.src.networks, 20, { ConnectionPath: "/c/m" })
        one(page, "expand").clicked()
        one(page, "moreFacts").clicked()
        tryVerify(function () { return list.interactive })
        waitForRendering(menu)
        verify(data.bar + menu.height <= data.screen - 24, data.bar + " + " + menu.height)
        var kept = ["current", "others", "vpn", "airplane", "settingsLink"]
        var before = kept.map(function (n) { return one(page, n).mapToItem(menu, 0, 0).y })
        list.contentY = list.contentHeight - list.height
        waitForRendering(menu)
        compare(kept.map(function (n) { return one(page, n).mapToItem(menu, 0, 0).y }), before)
        verify(before.every(function (y) { return y >= 56 && y < menu.height }), before)
        verify(low(one(page, "current"), menu) <= list.y + 0.5)
        verify(list.y + list.height <= before[1])
    }

    function test_saved_open_and_new_networks() {
        var menu = open(), page = menu.pageItem
        first(page, "Home-Guest").clicked()                 // saved
        page.openOthers()
        first(page, "Corner Bakery").clicked()              // no password
        compare(calls(page), JSON.stringify([["activate", "/c/2"], ["join", "/ap/Corner Bakery", ""]]))
        compare(page.title, "Wi-Fi")                        // it goes on where the network in use shows
        compare(all(page, "connecting").map(function (r) { return [r.title, r.detail] }), [["Corner Bakery", "Connecting"]])
        page.src.handler.calls = []
        page.openOthers()
        first(page, "Nila-Home").clicked()                  // asks for the password
        compare(page.openName, "Nila-Home")
        waitForRendering(menu)
        compare(first(page, "Nila-Home").detail, "Type the password for this network.")
        var field = one(page, "password")
        compare(field.echoMode, TextInput.Password)
        verify(field.inputMethodHints & Qt.ImhSensitiveData)
        verify(field.inputMethodHints & Qt.ImhHiddenText)
        verify(field.activeFocus)
        for (var i = 0; i < 4; i++) keyClick("abcd"[i])
        keyClick(Qt.Key_Return)
        compare(calls(page), "[]")                          // too short to be a Wi-Fi password
        // The list is made anew under the cursor, as when a signal changes: nothing typed is lost.
        var list = page.src.networks
        list.remove(2); add(list, "Nila-Home", { Signal: 90 })
        tryVerify(function () { var f = one(page, "password"); return f !== null && f.activeFocus })
        field = one(page, "password")
        compare(field.text, "abcd")
        keyClick("e"); keyClick("f")
        keyClick(Qt.Key_Return)
        compare(calls(page), JSON.stringify([["join", "/ap/Nila-Home", "abcdef"]]))
        compare(page.openName, "")
        compare(page.typed, "")
        compare(one(page, "connecting").title, "Nila-Home")
        page.src.handler.connectionActivationFailed("", "")
        compare(one(page, "connecting"), null)
        compare(first(page, "Nila-Home").detail, "Could not connect")       // shown here, though it is not saved
    }
    function test_connecting_then_in_use() {
        var menu = open(), page = menu.pageItem, list = page.src.networks
        first(page, "Home-Guest").clicked()
        compare(one(page, "connecting").title, "Home-Guest")
        list.setProperty(1, "ConnectionState", 1)
        list.setProperty(0, "ConnectionState", 0)
        wait(20)
        compare(one(page, "connecting").title, "Home-Guest")
        list.setProperty(1, "ConnectionState", 2)
        wait(20)
        compare(one(page, "connecting"), null)
        compare(one(page, "current").title, "Home-Guest")
        list.setProperty(1, "ConnectionState", 0)           // left again: it is not "Connecting" for ever
        wait(20)
        compare(one(page, "connecting"), null)
        compare(names(page), ["Home-5G", "Home-Guest"])
    }
    // KDE calls a new network without a password "unknown".
    function test_only_a_network_with_a_password_asks_for_one() {
        var menu = open(), page = menu.pageItem, list = page.src.networks
        var kinds = [["Tea Stall", 0, "Tea Stall. Security not known"], ["Print Room", 11, "Print Room. No password"], ["Old Router", 2, "Old Router. Needs a password"],
                     ["Terrace", 5, "Terrace. Needs a password"], ["Library", 9, "Library. Needs a password"], ["Office", 3, "Office. Needs a password"]]
        kinds.forEach(function (k) { add(list, k[0], { SecurityType: k[1] }) })
        page.openOthers()
        wait(20)
        kinds.forEach(function (k) { compare(first(page, k[0]).label, k[2]) })
        first(page, "Terrace").clicked()
        compare(page.openName, "Terrace")
        verify(one(page, "password") !== null)
        page.ask("")
        first(page, "Tea Stall").clicked()
        compare(page.openName, "")
        compare(calls(page), JSON.stringify([["join", "/ap/Tea Stall", ""]]))
    }
    // The access point's own flags decide what is said about a network that KDE calls "unknown".
    function test_an_unknown_network_is_called_open_only_when_its_access_point_says_so() {
        var menu = open(), page = menu.pageItem, list = page.src.networks, bus = FakeBus.AccessPoints
        function say(flags, wpa, rsn) { bus.said = { "/ap/Tea Stall": { Flags: flags, WpaFlags: wpa, RsnFlags: rsn } } }
        bus.said = {}
        add(list, "Tea Stall", { SecurityType: 0 })
        add(list, "Terrace", { SecurityType: 5 })
        page.openOthers()
        wait(20)
        function value() { return first(page, "Tea Stall").value }
        compare(value(), "Security not known")              // no answer yet
        bus.said = { "/ap/Tea Stall": { Flags: 0, WpaFlags: 0 } }
        compare(value(), "Security not known")              // not all of it
        say(0, 0, 0); compare(value(), "No password")
        say(2, 0, 0); compare(value(), "No password")       // it only has WPS
        say(1, 0, 0); compare(value(), "Security not known")
        say(3, 0, 0); compare(value(), "Security not known")
        say(0, 0x188, 0); compare(value(), "Security not known")
        say(0, 0, 0x188); compare(value(), "Security not known")
        say(0, 0, 0)
        compare(first(page, "Terrace").value, "")           // where KDE knows, nothing is asked
        list.setProperty(list.count - 2, "SpecificPath", "/ap/another")
        compare(value(), "Security not known")
        bus.said = {}
    }
    // Anyone can give a network this name: what was typed goes only to the one it was typed for.
    function test_another_network_with_the_same_name_gets_no_password_data() {
        return [{ tag: "one without a password", how: { SecurityType: 1 } }, { tag: "one of a kind not known", how: { SecurityType: 0 } },
                { tag: "an old kind", how: { SecurityType: 2 } }, { tag: "the same kind", how: {} }, { tag: "on another card", how: { DevicePath: "/dev/1" } }]
    }
    function test_another_network_with_the_same_name_gets_no_password(data) {
        for (var gone = 0; gone < 2; gone++) {              // 1: it was away for a moment in between
            var menu = open(), page = menu.pageItem, list = page.src.networks
            page.openOthers()
            first(page, "Nila-Home").clicked()
            var field = one(page, "password"), button = one(page, "connect")
            field.forceActiveFocus()
            keyClick("m"); keyClick("a"); keyClick("d"); keyClick("e"); keyClick("u"); keyClick("p")
            compare(page.typed, "madeup")
            list.remove(2)
            if (gone) {
                wait(20)
                compare([page.openName, page.typed], ["", ""])
            }
            add(list, "Nila-Home", Object.assign({ SpecificPath: "/ap/another" }, data.how))
            if (one(page, "connect")) one(page, "connect").clicked()
            wait(20)
            compare([page.openName, page.typed, one(page, "password")], ["", "", null])
            compare(calls(page), "[]")
            verify(menu.pageItem.backButton.activeFocus)
            var row = first(page, "Nila-Home"), asks = page.src.asks(list.get(list.count - 1))
            compare(row.detail, asks ? "This network changed. Type the password again." : "This network changed.")
            walk(row, function (c) { if (c.truncated !== undefined) verify(!c.truncated, c.text) })
            compare(row.height, 56)
            row.clicked()                                   // asked again: the field is empty, and the sentence gone
            verify(texts(page).join().indexOf("This network changed") < 0)
            if (one(page, "password")) compare(one(page, "password").text, "")
            menu.destroy()
        }
    }
    function test_a_network_that_changes_its_kind_closes_the_field() {
        var menu = open(), page = menu.pageItem, list = page.src.networks
        first(page, "Nila-Home") || page.openOthers()
        first(page, "Nila-Home").clicked()
        one(page, "password").text = page.typed = "made-up-pass"
        list.setProperty(2, "SecurityType", 1)
        if (one(page, "connect")) one(page, "connect").clicked()
        wait(20)
        compare([page.openName, page.typed, calls(page)], ["", "", "[]"])
        compare(first(page, "Nila-Home").detail, "This network changed.")          // it has no password to type
        list.setProperty(2, "SecurityType", 5)
        wait(20)
        compare(first(page, "Nila-Home").detail, "This network changed. Type the password again.")
        page.stepBack()
        page.openOthers()
        compare(first(page, "Nila-Home").detail, "")
    }
    function test_a_network_that_was_away_for_a_moment_did_not_change() {
        var menu = open(), page = menu.pageItem, list = page.src.networks
        page.openOthers()
        first(page, "Nila-Home").clicked()
        list.remove(2)
        wait(20)
        compare(page.openName, "")
        add(list, "Nila-Home")
        wait(20)
        compare(first(page, "Nila-Home").detail, "")
    }
    // A house with several access points: KDE moves the row to the strongest, and typing goes on.
    function test_the_same_network_on_another_access_point_keeps_the_field() {
        var menu = open(), page = menu.pageItem, list = page.src.networks
        page.openOthers()
        first(page, "Nila-Home").clicked()
        one(page, "password").text = page.typed = "made-up-pass"
        list.setProperty(2, "SpecificPath", "/ap/upstairs")
        wait(20)
        compare(one(page, "password").text, "made-up-pass")
        verify(one(page, "password").activeFocus)
        one(page, "connect").clicked()
        compare(calls(page), JSON.stringify([["join", "/ap/upstairs", "made-up-pass"]]))
    }
    function test_the_page_closes_while_the_list_still_changes() {
        failOnWarning(/WifiList/)
        for (var i = 0; i < 5; i++) {
            var menu = open()
            add(menu.pageItem.src.networks, "Terrace")
            menu.destroy()
            wait(20)
        }
    }
    // Nobody can stand beside your network under the very same drawn name.
    function test_two_networks_that_look_the_same_are_told_apart() {
        var menu = open(), page = menu.pageItem, list = page.src.networks
        add(list, "Home-\nGuest", { SpecificPath: "/ap/twin", Signal: 99 })
        list.move(list.count - 1, 0, 1)                     // first in the list, and stronger
        add(list, "Nila\u200c-Home")
        add(list, "\u202e")
        add(list, "\u3164")
        add(list, "constructor")
        page.openOthers()
        wait(20)
        compare(first(page, "Home-\nGuest").title, "Home-Guest (2)")
        compare(first(page, "Nila-Home").title, "Nila-Home")
        compare(first(page, "Nila\u200c-Home").title, "Nila\u200c-Home (2)")
        compare(first(page, "\u202e").title, "Unnamed network")
        compare(first(page, "\u3164").title, "Unnamed network (2)")
        compare(first(page, "constructor").title, "constructor")
        first(page, "Home-\nGuest").clicked()
        one(page, "password").text = "made-up-pass"
        one(page, "connect").clicked()
        compare(calls(page), JSON.stringify([["join", "/ap/twin", "made-up-pass"]]))       // the one that was pressed
        page.src.waiting = ""
        wait(20)
        compare(first(page, "Home-Guest").title, "Home-Guest")
        for (var i = 0; i < list.count; i++) if (list.get(i).ItemUniqueName === "Home-Guest") { list.remove(i); break }
        page.openOthers()
        wait(20)
        compare(first(page, "Home-\nGuest").title, "Home-Guest (2)")       // does not take the free name over
    }
    function test_a_code_that_comes_after_back_is_not_kept() {
        var menu = open(), page = menu.pageItem, handler = page.src.handler
        handler.slow = true
        one(page, "share").clicked()
        handler.wifiCodeReceived("WIFI:S:another;P:made-up;;", "another")
        compare(page.src.code, "")                          // the answer to another question
        page.stepBack()
        handler.wifiCodeReceived("WIFI:S:Home-5G;P:made-up;;", "Home-5G")
        compare(page.src.code, "")
        one(page, "share").clicked()
        handler.wifiCodeReceived("WIFI:S:Home-5G;P:made-up;;", "Home-5G")
        compare(page.src.code, "WIFI:S:Home-5G;P:made-up;;")
        page.stepBack()
        compare(page.src.code, "")
    }
    // A stranger chooses the name: it must not draw a second line, nor turn the text around it.
    function test_a_name_from_a_stranger_stays_on_its_own_line() {
        var menu = open(), page = menu.pageItem, list = page.src.networks, odd = "Cafe\nConnected\u2028\u202Eok"
        add(list, odd)
        list.setProperty(1, "ItemUniqueName", "Home\r\n\tGuest")
        list.setProperty(0, "ItemUniqueName", "Home\n5G")
        list.setProperty(5, "ItemUniqueName", "Office\nVPN")
        wait(20)
        function drawn(item) { var out = []; walk(item, function (c) { if (typeof c.lineCount === "number") { verify(c.lineCount <= 1, c.text); if (c.text) out.push(c.text) } }); return out }
        var current = one(page, "current")
        compare(current.height, 56)
        verify(drawn(current).indexOf("Home5G") >= 0, drawn(current))
        compare(one(page, "vpn").height, 44)
        verify(drawn(one(page, "vpn")).indexOf("OfficeVPN") >= 0)
        compare(first(page, "Home\r\n\tGuest").height, 40)
        compare(drawn(first(page, "Home\r\n\tGuest")), ["HomeGuest"])
        page.openOthers()
        wait(20)
        var row = first(page, odd)
        compare(row.height, 40)
        compare(drawn(row), ["CafeConnectedok"])
        compare(row.Accessible.name, "CafeConnectedok. Needs a password")
        row.clicked()
        one(page, "password").text = "made-up-pass"
        one(page, "connect").clicked()
        compare(calls(page), JSON.stringify([["join", "/ap/" + odd, "made-up-pass"]]))
        compare(page.src.waiting, odd)                      // its real name, as it is
        add(list, "\n\u202e")
        page.openOthers()
        wait(20)
        compare(first(page, "\n\u202e").title, "Unnamed network")
        page.stepBack()
        menu.back()
        verify(texts(menu.homeItem).join().indexOf("\n") < 0, texts(menu.homeItem))
    }
    function test_a_company_network_goes_to_the_full_window() {
        var menu = open(), page = menu.pageItem
        add(page.src.networks, "Kurinji-Office", { SecurityType: 8 })
        page.openOthers()
        var asked = createTemporaryObject(spyC, test, { target: menu, signalName: "requested" })
        first(page, "Kurinji-Office").clicked()
        compare(asked.signalArguments[0][0], "address:Wi-Fi")
        compare(page.openName, "")
    }

    function test_edit_opens_this_network() {
        var menu = open(), page = menu.pageItem
        var asked = createTemporaryObject(spyC, test, { target: menu, signalName: "requested" })
        mouseClick(one(page, "expand"))
        waitForRendering(menu)
        mouseClick(one(page, "edit"))
        compare(asked.signalArguments[0][0], "edit:0f1e2d3c-4b5a-6978-8796-a5b4c3d2e101")
    }

    function test_the_details_and_two_speeds() {
        var menu = open(), page = menu.pageItem
        mouseClick(one(page, "expand"))
        waitForRendering(menu)
        compare(one(page, "current").detail, "Connected")
        var t = texts(page)
        verify(t.indexOf("Wi-Fi link") >= 0, t)
        compare(one(page, "link").value, "585 Mbit/s")
        verify(t.indexOf("This is the link to the router, not your internet speed.") >= 0, t)
        verify(t.indexOf("Strong") >= 0, t)
        verify(t.indexOf("192.168.1.24") >= 0, t)
        verify(t.indexOf("Security type") < 0, t)
        compare(one(page, "moreFacts").label, "More details")
        mouseClick(one(page, "moreFacts"))
        waitForRendering(menu)
        t = texts(page)
        var wanted = ["Security type", "Frequency", "BSSID", "MAC address", "IPv4 default gateway", "IPv4 nameserver", "Fewer details"]
        compare(t.filter(function (x) { return wanted.indexOf(x) >= 0 }), wanted)
        // The link, the signal and the name are said once.
        verify(t.every(function (x) { return !/[Ss]peed$|MBit|Signal Strength|SSID\)/.test(x) || x === "BSSID" }), t)
    }
    function link(page) {
        var found = null
        walk(page, function (c) { if (c.item && c.item.mbit !== undefined) found = c.item })
        return found
    }
    function test_no_link_speed_no_row() {
        var menu = open(), page = menu.pageItem
        one(page, "expand").clicked()
        verify(one(page, "link") !== null)
        link(page).state.properties = { Bitrate: 0 }
        wait(20)
        compare(one(page, "link"), null)
        verify(texts(page).join().indexOf("router") < 0)
    }
    function test_what_goes_through_shows_while_it_does() {
        var menu = open(), page = menu.pageItem, list = page.src.networks
        page.src.pace = 200
        compare(one(page, "current").detail, "Connected")
        var bytes = 7e9, sent = 3e9
        function more(down, up) { bytes += down; sent += up; list.setProperty(0, "RxBytes", bytes); list.setProperty(0, "TxBytes", sent); wait(200) }
        for (var i = 0; i < 8; i++) more(240000, 16000)
        var line = one(page, "current").detail
        verify(/^In use now: [0-9.]+ [MK]B\/s down, [0-9]+ KB\/s up$/.test(line), line)
        compare(one(page, "current").height, 56)
        one(page, "expand").clicked()
        compare(one(page, "current").detail, "Connected")
        for (i = 0; i < 3; i++) more(240000, 16000)
        verify(/ down, .* up$/.test(one(page, "inUse").value), one(page, "inUse").value)
        tryCompare(one(page, "inUse"), "value", "Less than 10 KB/s", 3000)
        one(page, "expand").clicked()
        compare(one(page, "current").detail, "Connected")
    }
    function test_no_number_from_the_card_is_said_as_that() {
        var menu = open(), page = menu.pageItem, list = page.src.networks
        list.setProperty(0, "RxBytes", 0)
        list.setProperty(0, "TxBytes", 0)
        page.src.pace = 100
        one(page, "expand").clicked()
        compare(one(page, "inUse").value, "")
        tryCompare(one(page, "inUse"), "value", "No reading", 2000)
        list.setProperty(0, "RxBytes", 7e9)
        tryCompare(one(page, "inUse"), "value", "Less than 10 KB/s", 2000)
    }
    // As plasma-nm does it: bytes move only while the card's rate is not 0.
    function test_the_speed_moves_after_every_kind_of_change() {
        var menu = open(), page, list, bytes = 7e9, row = 0
        function moves(what) {
            page = menu.pageItem
            page.src.pace = 200
            for (var i = 0; i < 8; i++) {
                if (Fake.Cards.rate["/dev/0"] > 0) list.setProperty(row, "RxBytes", bytes += 240000)
                wait(200)
            }
            verify(one(page, "current").detail.indexOf("In use now: ") === 0, what + ": " + one(page, "current").detail)
        }
        list = menu.pageItem.src.networks
        moves("first")
        list.setProperty(1, "ConnectionState", 2)
        list.setProperty(0, "ConnectionState", 0)
        row = 1
        moves("another network")
        list.setProperty(1, "ConnectionState", 0)
        list.setProperty(1, "DevicePath", "")
        list.setProperty(1, "ConnectionState", 2)
        list.setProperty(1, "DevicePath", "/dev/0")
        moves("after Wi-Fi was off")
        add(list, "Home-5G", { ConnectionState: 2, ItemType: 1, ConnectionPath: "/c/9" })
        list.remove(0, 2)
        row = list.count - 1
        moves("a new row for it")
        menu.back()
        menu.reset()
        menu.open("wifi")
        list = menu.pageItem.src.networks
        row = 0
        moves("the page opened again")
    }
    function test_the_longest_speed_stays_on_one_line() {
        var menu = open(), page = menu.pageItem
        page.src.speeds = { "/dev/0": { known: true, active: true, down: 888000000, up: 888000000 } }
        waitForRendering(menu)
        compare(one(page, "current").height, 56)
        walk(one(page, "current"), function (c) { if (c.truncated !== undefined) verify(!c.truncated, c.text) })
    }
    function test_disconnect_and_forget_asks_first() {
        var menu = open(), page = menu.pageItem
        one(page, "expand").clicked()
        waitForRendering(menu)
        var forget = one(page, "forget")
        mouseClick(forget)
        compare(calls(page), "[]")
        compare(forget.text, "Forget this network?")
        mouseClick(forget)                                  // the second half of a double click
        wait(300)
        mouseClick(forget)
        compare(calls(page), "[]")
        compare(forget.text, "Forget this network?")
        wait(300)
        mouseClick(forget)
        compare(calls(page), JSON.stringify([["forget", "/c/1"]]))
        mouseClick(one(page, "disconnect"))
        compare(calls(page), JSON.stringify([["forget", "/c/1"], ["disconnect", "/c/1"]]))
    }

    function test_share_shows_a_code_and_forgets_it_on_back() {
        var menu = open(), page = menu.pageItem
        mouseClick(one(page, "share"))
        waitForRendering(menu)
        compare(page.title, "Share this Wi-Fi")
        compare(page.src.code, "WIFI:S:Home-5G;;")
        compare(names(page).length + all(page, "airplane").length + all(page, "others").length, 0)
        menu.back()
        compare(menu.page, "wifi")
        compare(page.title, "Wi-Fi")
        compare(page.src.code, "")
        menu.back()
        compare(menu.page, "")
    }

    function test_by_keyboard() {
        var menu = open(), page = menu.pageItem, window = test.Window.window
        function on() { return window.activeFocusItem }
        page.backButton.forceActiveFocus(Qt.TabFocusReason)
        var seen = []
        for (var i = 0; i < 12 && on() !== one(page, "settingsLink"); i++) { keyClick(Qt.Key_Down); verify(on().visualFocus); seen.push(on().objectName || on().label) }
        compare(seen, ["wifiSwitch", "share", "expand", "network", "others", "Office VPN", "Airplane mode", "settingsLink"])
        for (i = 0; i < 3; i++) keyClick(Qt.Key_Up)
        compare(on().objectName, "others")
        keyClick(Qt.Key_Return)
        compare(page.title, "Other networks")
        compare(on(), page.backButton)
        keyClick(Qt.Key_Down); keyClick(Qt.Key_Return)
        compare(on().objectName, "password")
        keyClick(Qt.Key_Escape)                             // closes the field, not the page
        compare(page.openName, "")
        compare(page.title, "Other networks")
        tryVerify(function () { return on() && on().objectName === "network" && on().title === "Nila-Home" })
        // Its row goes and comes again further down: the keyboard stays with it.
        var list = page.src.networks
        list.remove(2); add(list, "Nila-Home", { Signal: 5 })
        tryVerify(function () { return on() && on().objectName === "network" && on().title === "Nila-Home" })
        keyClick(Qt.Key_Escape)
        compare(page.title, "Wi-Fi")
        compare(on().objectName, "others")
        verify(on().visualFocus)
        first(page, "Home-Guest").forceActiveFocus(Qt.TabFocusReason)
        keyClick(Qt.Key_Return)                             // its row turns into "Connecting": Back has the keyboard
        tryVerify(function () { return on() === page.backButton })
        keyClick(Qt.Key_Escape)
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
        compare(names(page).length + all(page, "others").length, 0)
        menu.net.enabled.wirelessHwEnabled = false
        verify(texts(page).indexOf("Wi-Fi is off by a switch or key on this computer.") >= 0)
    }

    // The rate belongs to the card, not to a row: NetworkManager has one for everyone.
    function test_a_card_is_counted_while_the_page_is_open() {
        var menu = open(), page = menu.pageItem, list = page.src.networks
        compare(Fake.Cards.rate["/dev/0"], 2000)
        // The network is joined again: the new row comes first, the old one goes after it.
        add(list, "Home-5G", { ConnectionState: 2, ItemType: 1, ConnectionPath: "/c/9", RxBytes: 5000000 })
        list.remove(0)
        wait(50)
        compare(Fake.Cards.rate["/dev/0"], 2000)
        // And a row that is in use before it has its card.
        list.setProperty(list.count - 1, "DevicePath", "")
        compare(Fake.Cards.rate["/dev/0"], 0)
        list.setProperty(list.count - 1, "DevicePath", "/dev/0")
        compare(Fake.Cards.rate["/dev/0"], 2000)
        list.setProperty(list.count - 1, "ConnectionState", 0)
        compare(Fake.Cards.rate["/dev/0"], 0)
    }
    // The two orders in which the rate used to stay at 0.
    function test_a_card_is_counted_after_the_network_changes_and_after_wifi_was_off() {
        var list = open().pageItem.src.networks, rate = Fake.Cards.rate
        list.setProperty(1, "ConnectionState", 2)           // the new network is in use before the old one is not
        list.setProperty(0, "ConnectionState", 0)
        compare(rate["/dev/0"], 2000)
        list.setProperty(1, "ConnectionState", 0)
        list.setProperty(1, "DevicePath", "")
        compare(rate["/dev/0"], 0)
        list.setProperty(1, "ConnectionState", 2)           // in use before plasma-nm gives it its card back
        compare(rate["/dev/0"], 0)
        list.setProperty(1, "DevicePath", "/dev/0")
        compare(rate["/dev/0"], 2000)
    }
    function test_an_old_page_that_goes_late_does_not_stop_the_new_one() {
        var menu = open()
        menu.reset()                                        // the old page is gone only some time later
        menu.open("wifi")
        verify(menu.pageItem !== null)
        wait(50)
        compare(Fake.Cards.rate["/dev/0"], 2000)
        var second = open()                                 // the same menu on another screen
        menu.reset()
        wait(50)
        compare(Fake.Cards.rate["/dev/0"], 2000)
        second.reset()
        wait(50)
        compare(Fake.Cards.rate["/dev/0"], 0)
    }

    function test_cable_without_a_wifi_card() {
        var net = createTemporaryObject(netC, test)
        net.devices.wirelessDeviceAvailable = false
        var menu = open({ net: net })
        compare(menu.pageItem.title, "Cable")
        verify(texts(menu.pageItem).indexOf("No Wi-Fi card found") >= 0)
        compare(one(menu, "wifiSwitch"), null)
        // The cable's own speed is KDE's row; the sentence about a router is not for it.
        var page = menu.pageItem, list = page.src.networks
        list.clear()
        add(list, "Cable connection", { Type: 13, ConnectionState: 2, ConnectionPath: "/c/5", ConnectionDetailsModel: list.details(13) })
        waitForRendering(menu)
        compare(all(page, "share").length + all(page, "others").length, 0)
        one(page, "expand").clicked()
        one(page, "moreFacts").clicked()
        waitForRendering(menu)
        var t = texts(page)
        verify(t.indexOf("1 GBit/s") >= 0 && t.indexOf("Connection speed") >= 0, t)
        verify(t.indexOf("Wi-Fi link") < 0 && t.indexOf("Signal") < 0, t)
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
