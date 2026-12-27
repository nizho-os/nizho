import QtQuick
import QtTest
import org.kde.plasma.workspace.dbus as DBus
import "../../desktop/plasma-quicksettings/contents/ui" as M
import "../../desktop/plasma-quicksettings/contents/ui/parts" as P
import "../../desktop/plasma-quicksettings/contents/ui/backend" as B

// The hotspot in the menu, with the real adapter over a made-up service: the same states as
// nizho-shell/nizho-hotspot/examples/made_up.rs, and the ones where no answer comes.
TestCase {
    id: test
    name: "MenuHotspot"
    when: windowShown
    width: 460
    height: 1000
    visible: true

    function i18n(text) {
        for (var i = 1; i < arguments.length; i++) text = text.replace("%" + i, arguments[i])
        return text
    }

    readonly property string secret: "made-up-pass-1"
    P.Theme { id: light }
    P.Theme { id: dark; dark: true }
    Component { id: netC; B.Network {} }
    Component { id: hotspotC; B.Hotspot {} }
    Component { id: menuC; M.Menu { t: light; animate: false } }
    Component { id: spyC; SignalSpy {} }

    // --- the made-up service ---
    property var s: null
    property var hs: null
    function wrap(v) { return typeof v === "boolean" ? v : { value: v } }
    function row(o) { var r = {}; for (var k in o) r[k] = wrap(o[k]); return r }
    function device(n) {
        var all = [["02:00:00:00:10:01", "10.42.0.23", "Kurinji-phone", 745], ["02:00:00:00:10:02", "10.42.0.31", "Marutham-tab", 490],
                   ["02:00:00:00:10:03", "10.42.0.57", "", 130], ["02:00:00:00:10:04", "", "Neithal-laptop", 4815]][n]
        return { address: all[0], ip: all[1], name: all[2], seconds: all[3], renamed: false, stopped: false }
    }
    readonly property var two: [{ address: "02:00:00:00:20:01", name: "Palai-phone", when: 1798115520, renamed: false },
                                { address: "02:00:00:00:20:02", name: "", when: 0, renamed: false }]
    function scenario(more) {
        s = Object.assign({ state: "off", reason: "", error: "", can: "yes", wifi: "", internet: "cable", meeting: false, minutes: 10,
                            name: "Nizho-4821", devices: [], blocked: [], block: "gone", unblock: "done", there: true, mute: [], fails: {} }, more)
    }
    function tell() {
        if (!hs.values || !s) return
        hs.values.properties = { State: wrap(s.state), OffReason: wrap(s.reason), LastError: wrap(s.error), Name: wrap(s.name), AutoOffMinutes: wrap(s.minutes) }
    }
    function set(more) { Object.assign(s, more); tell() }
    function answer(message, reply) {
        // The first call starts the service, as the bus does.
        if (!hs.watcher.registered) { hs.watcher.registered = true; tell() }
        if (!s) return
        var m = message.member, a = message.arguments[0]
        if (s.mute.indexOf("all") >= 0 || s.mute.indexOf(m) >= 0) return
        if (s.fails[m]) { reply.fail("org.nizho.Hotspot1.Error." + s.fails[m]); return }
        if (m === "GetSituation") reply.done(row({ can: s.can, wifi: s.state === "off" ? s.wifi : "", internet: s.internet, meeting: s.meeting }))
        else if (m === "GetDevices") reply.done(s.state === "on" ? s.devices.map(row) : [])
        else if (m === "GetBlocked") reply.done(s.blocked.map(row))
        else if (m === "GetPassword") reply.done(wrap(secret))
        else if (m === "GetJoinCode") reply.done(wrap("WIFI:T:WPA;S:" + s.name + ";P:" + secret + ";;"))
        else if (m === "TurnOn") { set({ state: "starting", reason: "", error: "" }) }
        else if (m === "TurnOff") { set({ state: "off", reason: "user" }); reply.done() }
        else if (m === "Block") {
            var d = s.devices.filter(function (x) { return x.address === a })[0]
            s.blocked = s.blocked.filter(function (x) { return x.address !== a })
            if (s.block === "gone") s.devices = s.devices.filter(function (x) { return x !== d })
            s.blocked = [{ address: a, name: d.name, when: 1798115520, renamed: false }].concat(s.blocked)
            // As the root helper: the list is written first, then the rule may fail.
            if (s.block === "failed") { reply.fail("org.nizho.Hotspot1.Error.BlockFailed"); return }
            d.stopped = true
            reply.done(wrap(s.block))
        }
        else if (m === "Unblock") { s.blocked = s.blocked.filter(function (x) { return x.address !== a }); reply.done(wrap(s.unblock)) }
        else if (m === "SetName") { set({ name: a }); reply.done() }
        else reply.done()
    }

    function init() {
        DBus.SessionBus.calls = []
        DBus.SessionBus.answer = answer
        failOnWarning(/TypeError|ReferenceError|Unable to assign|binding loop|non-existent/i)
    }
    function cleanup() {
        // The page goes first, as on the desktop.
        if (shown) { shown.reset(); tryVerify(function () { return !shown.pageItem }) }
        shown = null
        wait(1)
        DBus.SessionBus.answer = null
        hs = null
    }
    property var shown: null

    // --- looking ---
    function walk(item, visit) {
        for (var i = 0; i < item.children.length; i++) {
            var c = item.children[i]
            if (!c.visible) continue
            visit(c)
            walk(c, visit)
        }
    }
    function all(item, name) { var found = []; walk(item, function (c) { if (c.objectName === name) found.push(c) }); return found }
    function one(item, name) { return all(item, name)[0] || null }
    function texts(item) { var out = []; walk(item, function (c) { if (c instanceof Text && c.text !== "") out.push(c.text.replace(/\u00a0/g, " ")) }); return out }
    function says(item, text) { return texts(item).indexOf(text) >= 0 }
    function called(member) { return DBus.SessionBus.calls.filter(function (c) { return c.member === member }) }
    function press(item) { verify(item !== null, "nothing to press"); waitForRendering(item, 50); mouseClick(item) }

    function start(more, menuProps) {
        scenario(more)
        hs = createTemporaryObject(hotspotC, test)
        if (s.state !== "off") { hs.watcher.registered = true; tell() }
        var net = createTemporaryObject(netC, test)
        net.sharing = Qt.binding(function () { return !!hs && hs.running })
        var menu = createTemporaryObject(menuC, test, Object.assign({ net: net, hotspot: hs }, menuProps))
        shown = menu
        menu.open("wifi")
        waitForRendering(menu, 200)
        return menu
    }
    function openPage(more, menuProps) {
        var menu = start(more, menuProps)
        press(one(menu, "hotspotRow").button)
        compare(menu.page, "hotspot")
        if (s.mute.length === 0) tryVerify(function () { return hs.situation !== null })
        wait(20)
        return menu
    }

    // --- not offered (hotspotOffered: false in main.qml), but another program can turn it on ---
    function test_not_offered_and_off_shows_nothing() {
        var menu = start({}, { hotspotOffered: false })
        compare(one(menu, "hotspotRow"), null)
        // The service is there for a moment, for the page in Settings: still nothing.
        hs.watcher.registered = true
        tell()
        wait(20)
        compare(one(menu, "hotspotRow"), null)
        verify(!texts(menu).some(function (t) { return t.toLowerCase().indexOf("hotspot") >= 0 }), texts(menu))
        compare(DBus.SessionBus.calls.length, 0)
    }
    function test_not_offered_but_on_is_shown_and_can_be_turned_off() {
        var menu = start({}, { hotspotOffered: false })
        // The menu is open when it comes on.
        hs.watcher.registered = true
        set({ state: "on", devices: [device(0)] })
        tryVerify(function () { return one(menu, "hotspotRow") !== null })
        tryCompare(one(menu, "hotspotRow"), "detail", "Nizho-4821, 1 device")
        compare(one(menu, "hotspotRow").title, "Hotspot on")
        menu.back()
        tryCompare(menu, "page", "")
        verify(says(menu.homeItem, "Hotspot"), texts(menu.homeItem))      // the Wi-Fi tile
        menu.open("wifi")
        // The switch turns it off, and nothing is offered after that.
        press(one(menu, "hotspotRowSwitch"))
        tryVerify(function () { return one(menu, "hotspotRow") === null })
        compare(called("TurnOff").length, 1)
        compare(menu.page, "wifi")
        verify(menu.pageItem.backButton.activeFocus)
        verify(!texts(menu).some(function (t) { return t.toLowerCase().indexOf("hotspot") >= 0 }), texts(menu))
    }
    function test_not_offered_the_page_goes_with_the_hotspot_data() { return [{ tag: "hotspot" }, { tag: "hotspotdevices" }] }
    function test_not_offered_the_page_goes_with_the_hotspot(data) {
        var menu = openPage({ state: "on", devices: [device(0)], blocked: two }, { hotspotOffered: false })
        tryVerify(function () { return one(menu, "blockedRow") !== null })
        if (data.tag === "hotspotdevices") press(one(menu, "blockedRow").button)
        compare(menu.page, data.tag)
        // A change of the name restarts it: the page stays.
        set({ state: "starting" })
        wait(20)
        compare(menu.page, data.tag)
        set({ state: "on" })
        if (data.tag === "hotspot") press(one(menu, "hotspotSwitch"))
        else set({ state: "off", reason: "user" })
        tryCompare(menu, "page", "wifi")
        compare(one(menu, "hotspotRow"), null)
        verify(menu.pageItem.backButton.activeFocus)
        hs.watcher.registered = false
        wait(20)
    }

    // The hotspot is on and its service hangs. Asking again must not take away the only place that shows it.
    function test_not_offered_try_again_keeps_the_page_and_the_row() {
        var menu = openPage({ state: "on", devices: [device(0)] }, { hotspotOffered: false })
        tryVerify(function () { return one(menu, "block") !== null })
        s.mute = ["all"]
        hs.silent = true                    // what the limit of an unanswered call does
        tryVerify(function () { return one(menu, "tryAgain") !== null })
        // Asked again, the bus has nothing to say either.
        var there = s
        s = null
        press(one(menu, "tryAgain"))
        compare(hs.told, "")
        wait(30)
        compare(menu.page, "hotspot")
        verify(hs.running)
        menu.back()
        tryVerify(function () { return one(menu, "hotspotRow") !== null })
        // It answers: off. Then nothing shows any more.
        s = there
        set({ state: "off", reason: "user", mute: [] })
        tryVerify(function () { return one(menu, "hotspotRow") === null })
    }
    // The panel was started again meanwhile: it has never heard from the service.
    function test_not_offered_a_service_that_hangs_from_the_start_is_shown() {
        var menu = start({ mute: ["all"] }, { hotspotOffered: false })
        s.state = ""
        hs.values
        hs.stuck.interval = 50
        hs.watcher.registered = true
        wait(20)
        compare(one(menu, "hotspotRow"), null)
        tryVerify(function () { return one(menu, "hotspotRow") !== null })
        press(one(menu, "hotspotRow").button)
        tryCompare(menu, "page", "hotspot")
        tryVerify(function () { return says(menu.pageItem, "The hotspot service did not answer.") }, 1000, String(texts(menu.pageItem)))
        press(one(menu, "tryAgain"))
        wait(10)
        compare(menu.page, "hotspot")
        // Its name leaves the bus: the hotspot is off.
        hs.watcher.registered = false
        tryCompare(menu, "page", "wifi")
        compare(one(menu, "hotspotRow"), null)
    }

    // --- the row ---
    function test_the_row_does_not_start_the_service() {
        var menu = start({})
        var row = one(menu, "hotspotRow")
        compare(row.title, "Hotspot")
        compare(row.value, "Off")
        compare(row.button.label, "Hotspot. Off")
        wait(50)
        compare(DBus.SessionBus.calls.length, 0)
        compare(hs.values, null)
    }
    function test_no_row_without_the_hotspot_or_the_card() {
        scenario({})
        hs = createTemporaryObject(hotspotC, test)
        var net = createTemporaryObject(netC, test)
        var menu = createTemporaryObject(menuC, test, { net: net })
        menu.open("wifi")
        compare(one(menu, "hotspotRow"), null)
        verify(!texts(menu).some(function (t) { return t.toLowerCase().indexOf("hotspot") >= 0 }))
        net.devices.wirelessDeviceAvailable = false
        menu = createTemporaryObject(menuC, test, { net: net, hotspot: hs })
        menu.open("wifi")
        compare(one(menu, "hotspotRow"), null)
    }
    function test_the_wifi_page_while_it_is_on() {
        var menu = start({ state: "on", devices: [device(0), device(1), device(2)] })
        var row = one(menu, "hotspotRow")
        compare(row.title, "Hotspot on")
        tryCompare(row, "detail", "Nizho-4821, 3 devices")
        verify(says(menu, "While the hotspot is on, this computer can't use Wi-Fi itself."))
        verify(!says(menu, "Other networks"))
        compare(all(menu, "current").length, 0)
        compare(one(menu, "wifiSwitch").enabled, false)
        compare(one(menu, "wifiSwitch").on, false)
        verify(says(menu, "Office VPN"))
        s.devices = [device(0)]
        tryCompare(row, "detail", "Nizho-4821, 1 device", 5000)
        s.devices = []
        tryCompare(row, "detail", "Nizho-4821, no device", 5000)
        press(one(menu, "hotspotRowSwitch"))
        tryCompare(row, "title", "Hotspot")
        compare(called("TurnOff").length, 1)
        verify(says(menu, "Other networks"))
        verify(row.button.activeFocus)
    }
    function test_the_tile_of_the_first_view() {
        var menu = start({ state: "on" })
        menu.back()
        waitForRendering(menu)
        var tile = one(menu.homeItem, "wifi")
        compare(tile.detail, "Hotspot")
        verify(tile.whole)
        mouseClick(tile.mainButton)                          // opens the page, does not cut the hotspot
        compare(menu.page, "wifi")
        compare(menu.net.handler.calls.length, 0)
    }

    // --- off ---
    function test_off() {
        var menu = openPage({ blocked: two })
        var t = texts(menu.pageItem)
        verify(t.indexOf("Let phones and laptops join this computer") >= 0, t)
        verify(t.indexOf("They get internet from your cable or a phone on USB.") >= 0, t)
        verify(t.indexOf("Turns off on sleep, or after 10 minutes with no device connected. While the hotspot is on, this computer can't use Wi-Fi itself.") >= 0, t)
        tryVerify(function () { return says(menu.pageItem, "2 blocked") })
        compare(one(menu, "hotspotName").text, "Nizho-4821")
        compare(one(menu, "settingsLink"), null)
        press(one(menu, "hotspotSwitch"))
        tryCompare(hs, "told", "starting")
        verify(says(menu.pageItem, "Starting Nizho-4821"))
        compare(one(menu, "hotspotSwitch").enabled, false)
        compare(one(menu, "changeName"), null)
        set({ state: "on" })
        tryVerify(function () { return says(menu.pageItem, "Scan to connect") })
        tryCompare(hs, "code", "WIFI:T:WPA;S:Nizho-4821;P:" + secret + ";;")
        compare(called("TurnOn").length, 1)
    }
    function test_starting_shows_before_the_service_has_said_anything() {
        var menu = openPage({ mute: ["TurnOn"] })
        press(one(menu, "hotspotSwitch"))
        compare(hs.state, "starting")
        compare(hs.told, "off")
        verify(says(menu.pageItem, "Starting Nizho-4821"))
        compare(called("TurnOn").length, 1)
    }
    function test_never_turns_off_by_itself() {
        var menu = openPage({ minutes: 0 })
        verify(says(menu.pageItem, "Turns off on sleep. While the hotspot is on, this computer can't use Wi-Fi itself."), texts(menu.pageItem))
    }
    function test_off_on_wifi_says_what_it_costs() {
        var menu = openPage({ wifi: "Home-5G", internet: "none", meeting: true })
        verify(says(menu.pageItem, "Turning on the hotspot takes this computer off Home-5G."))
        verify(says(menu.pageItem, "Phones could then connect, but get no internet unless you plug in a cable or a phone on USB."))
        verify(says(menu.pageItem, "Meeting mode is on. A call on this Wi-Fi may drop."))
        verify(says(menu.pageItem, "Devices join with this name and password."))
        press(one(menu, "turnOn"))
        tryCompare(hs, "told", "starting")
    }
    function test_share_this_wifi_instead() {
        var menu = openPage({ wifi: "Home-5G", internet: "none" })
        press(one(menu, "shareInstead"))
        compare(menu.page, "wifi")
        compare(menu.pageItem.title, "Share this Wi-Fi")
        compare(menu.pageItem.src.code, "WIFI:S:Home-5G;;")
        compare(called("TurnOn").length, 0)
    }
    // The Wi-Fi drops as Share is pressed. The code holds the password: it comes within two seconds, or not at all.
    function test_share_does_not_wait_for_a_later_network_data() {
        return [{ tag: "back at once", code: "WIFI:S:Home-5G;;" }, { tag: "back later", code: "", then: function () { wait(2100) } },
                { tag: "after a press", code: "", then: function (page) { mouseClick(page, 220, 28) } },
                { tag: "after Back", code: "", then: function (page) { page.stepBack() } },
                { tag: "after other networks", code: "", then: function (page) { page.openOthers(); page.closeOthers() } }]
    }
    function test_share_does_not_wait_for_a_later_network(data) {
        var menu = start({ wifi: "Home-5G" }), page = menu.pageItem, list = page.src.networks
        list.setProperty(0, "ConnectionState", 0)
        page.shareWanted = true                             // as the page is opened for it, now without a network
        page.shareNow()
        verify(!page.sharing)
        if (data.then) data.then(page)
        list.setProperty(0, "ConnectionState", 2)
        tryVerify(function () { return page.sharing || one(menu, "current") !== null })
        wait(50)
        compare(page.src.code, data.code)
        compare(page.sharing, data.code !== "")
    }
    function test_reasons_data() {
        return [{ tag: "idle", text: "Turned off: no device was connected for 10 minutes." },
                { tag: "sleep", text: "Turned off because the computer slept." },
                { tag: "ended", text: "Something else turned it off." },
                { tag: "user", text: "" }]
    }
    function test_reasons(data) {
        var menu = openPage({ state: "on" })
        set({ state: "off", reason: data.tag })
        tryCompare(menu.pageItem, "under", data.text)
        // The service leaves, and comes back without the reason: it stays until the next start.
        hs.watcher.registered = false
        compare(hs.state, "off")
        s.reason = ""
        hs.look()
        tryCompare(hs.watcher, "registered", true)
        compare(menu.pageItem.under, data.text)
        press(one(menu, "hotspotSwitch"))
        tryCompare(hs, "told", "starting")
        compare(hs.reason, "")
    }

    // --- no hotspot to be had ---
    function test_cannot_data() {
        return [{ tag: "wifi-off", text: "Wi-Fi is turned off.", sw: false },
                { tag: "no-service", text: "The network service did not answer.", sw: false },
                { tag: "cannot-share", text: "This Wi-Fi card can't make a hotspot.", sw: true },
                { tag: "no-card", text: "This computer has no Wi-Fi card.", sw: false }]
    }
    function test_cannot(data) {
        var menu = openPage({ can: data.tag, wifi: data.tag === "cannot-share" ? "Home-5G" : "" })
        verify(says(menu.pageItem, data.text), texts(menu.pageItem))
        verify(!says(menu.pageItem, "Name"))
        var sw = one(menu, "hotspotSwitch")
        compare(sw !== null, data.sw)
        if (sw) compare(sw.enabled, false)
        if (data.tag === "cannot-share") verify(says(menu.pageItem, "Share Home-5G"))
        if (data.tag === "wifi-off") {
            press(one(menu, "turnOnWifi"))
            compare(menu.net.handler.calls, [true])
        }
    }
    function test_it_did_not_start() {
        var menu = openPage({ wifi: "Home-5G" })
        press(one(menu, "turnOn"))
        tryCompare(hs, "told", "starting")
        set({ state: "off", reason: "failed", error: "DidNotStart" })
        tryVerify(function () { return says(menu.pageItem, "The hotspot did not start.") })
        verify(says(menu.pageItem, "This computer is back on Home-5G."), texts(menu.pageItem))
        press(one(menu, "tryAgain"))
        tryCompare(hs, "told", "starting")
        compare(called("TurnOn").length, 2)
    }
    function test_a_refusal_shows_its_sentence() {
        var menu = openPage({ fails: { TurnOn: "NotAllowed" } })
        press(one(menu, "hotspotSwitch"))
        tryVerify(function () { return says(menu.pageItem, "Only the person signed in at the screen can do this.") })
        menu.back()
        compare(hs.failure, "")                             // said once, not for ever
    }

    // --- no answer ---
    function test_a_service_that_never_answers() {
        var menu = openPage({ mute: ["all"] })
        compare(hs.silent, false)
        compare(one(menu, "hotspotSwitch").enabled, false)
        tryVerify(function () { return says(menu.pageItem, "The hotspot service did not answer.") }, 11500)
        compare(one(menu, "hotspotSwitch"), null)
        verify(called("GetSituation").length <= 4)
        s.mute = []
        press(one(menu, "tryAgain"))
        tryVerify(function () { return says(menu.pageItem, "Let phones and laptops join this computer") })
    }
    function test_a_block_without_an_answer() {
        var menu = openPage({ state: "on", devices: [device(0)], mute: ["Block"] })
        tryVerify(function () { return one(menu, "block") !== null })
        press(one(menu, "block"))
        // Its limit is 40 s; the test does not wait that long.
        hs.limitMaker = shortLimit
        press(one(menu, "blockNow"))
        tryVerify(function () { return says(menu.pageItem, "The hotspot service did not answer.") }, 3000)
        compare(called("Block")[0].arguments[0], "02:00:00:00:10:01")
        compare(called("Block")[0].signature, "(s)")
        verify(one(menu, "block") !== null)                 // it can be tried again
        compare(hs.blocked.count, 0)
    }
    // A start whose answer never comes: not "Starting" for ever.
    function test_a_start_without_an_answer() {
        var menu = openPage({ mute: ["TurnOn"] })
        hs.limitMaker = shortLimit
        press(one(menu, "hotspotSwitch"))

        tryVerify(function () { return says(menu.pageItem, "The hotspot service did not answer.") }, 3000)
        compare(hs.state, "off")
    }
    // Nothing the service answers with is written anywhere.
    function test_the_password_is_not_logged() {
        failOnWarning(/.?/)
        var menu = openPage({ state: "on" })
        press(one(menu, "showPassword"))
        tryCompare(hs, "password", secret)
        press(one(menu, "changePassword"))
        one(menu, "field").text = "another-made-up"
        press(one(menu, "change"))
        tryCompare(menu.pageItem, "asking", "")
        var said = DBus.SessionBus.calls.filter(function (c) { return JSON.stringify(c).indexOf("another-made-up") >= 0 })
        compare(said.length, 1)
        compare(said[0].member, "SetPassword")
    }
    Component { id: shortLimit; Timer { property int asked; running: true; Component.onCompleted: interval = 200 } }

    // --- on ---
    function test_on_with_devices() {
        var menu = openPage({ state: "on", devices: [device(0), device(1), device(2), device(3)], blocked: two })
        compare(menu.pageItem.under, "Devices use the internet from your cable.")
        tryVerify(function () { return says(menu.pageItem, "4 connected") })
        var t = texts(menu.pageItem)
        verify(t.indexOf("10.42.0.23. Connected 12 min.") >= 0, t)
        verify(t.indexOf("Unnamed device") >= 0, t)
        verify(t.indexOf("10.42.0.57. Address ending 10:03. Connected 2 min.") >= 0, t)
        verify(t.indexOf("No IP address yet. Connected 1 h 20 min.") >= 0, t)
        verify(t.indexOf("2 blocked") >= 0, t)
        verify(t.indexOf("While the hotspot is on, this computer can't use Wi-Fi itself.") >= 0, t)
        compare(one(menu, "block").label, "Block Kurinji-phone")
    }
    function test_on_without_internet_and_devices() {
        var menu = openPage({ state: "on", internet: "none", blocked: two })
        compare(menu.pageItem.under, "Connected devices get no internet: this computer has none by cable or USB phone.")
        tryVerify(function () { return says(menu.pageItem, "No device connected") })
        // Nothing else to list, so the blocked ones are here.
        tryVerify(function () { return says(menu.pageItem, "Palai-phone") })
        verify(says(menu.pageItem, "Address ending 20:02. Time not known."), texts(menu.pageItem))
        verify(says(menu.pageItem, "A phone can change its address and come back. To keep someone out, change the password."))
        compare(one(menu, "blockedRow"), null)
        press(one(menu, "newPassword"))
        verify(says(menu.pageItem, "This restarts the hotspot. Every device has to connect again. This computer makes up the new password."), texts(menu.pageItem))
        press(one(menu, "keep"))
        compare(called("NewPassword").length, 0)
        press(one(menu, "newPassword"))
        press(one(menu, "makeUp"))
        tryVerify(function () { return called("NewPassword").length === 1 && menu.pageItem.asking === "" })
    }
    function test_no_device_is_not_said_before_the_first_answer() {
        var menu = openPage({ state: "on", mute: ["GetDevices"] })
        tryVerify(function () { return menu.pageItem.face === "on" })
        wait(50)
        verify(!says(menu.pageItem, "No device connected"), texts(menu.pageItem))
        verify(!says(menu.pageItem, "Each device appears here when it joins."))
        verify(says(menu.pageItem, "Devices"))
    }
    function test_the_devices_could_not_be_read() {
        var menu = openPage({ state: "on", fails: { GetDevices: "Devices" } })
        tryVerify(function () { return says(menu.pageItem, "The devices could not be read.") })
        verify(!says(menu.pageItem, "No device connected"))
    }

    // --- blocking ---
    function test_block_asks_first() {
        var menu = openPage({ state: "on", devices: [device(0), device(1)] })
        tryVerify(function () { return all(menu, "block").length === 2 })
        press(one(menu, "block"))
        verify(says(menu.pageItem, "Block Kurinji-phone?"))
        verify(says(menu.pageItem, "10.42.0.23. Address ending 10:01.\nThis stops its traffic and tries to disconnect it. You can unblock it later."), texts(menu.pageItem))
        tryCompare(one(menu, "keep"), "activeFocus", true)
        keyClick(Qt.Key_Escape)                              // answers the question, not the page
        compare(menu.page, "hotspot")
        compare(menu.pageItem.asking, "")
        tryVerify(function () { return one(menu, "block").activeFocus })
        press(one(menu, "block"))
        press(one(menu, "blockNow"))
        tryVerify(function () { return says(menu.pageItem, "1 connected") })
        tryVerify(function () { return says(menu.pageItem, "1 blocked") })
        verify(says(menu.pageItem, "See it, or unblock it."))
        // The row went with the keyboard in it.
        tryVerify(function () { return menu.pageItem.backButton.activeFocus })
    }
    // A stranger chooses the name of a device: no second line, and no look-alike that is not told apart.
    function test_a_device_name_from_a_stranger_is_cleaned() {
        var odd = device(1)
        odd.name = "Kurinji\n\u202E-phone"
        var hs = openPage({ state: "on", devices: [device(0), odd] }).hotspot
        compare(hs.nameOf(odd), "Kurinji-phone")
        verify(hs.isShared("Kurinji-phone"))
        compare(hs.nameOf({ name: "\n\u200b" }), "Unnamed device")
    }
    // A phone chooses its own name, also the one of another phone.
    function test_two_devices_with_one_name_can_be_told_apart() {
        var twin = device(1)
        twin.name = "Kurinji-phone"
        var menu = openPage({ state: "on", devices: [device(0), twin, device(3)] })
        tryVerify(function () { return says(menu.pageItem, "10.42.0.31. Address ending 10:02. Connected 8 min.") }, 3000)
        verify(says(menu.pageItem, "10.42.0.23. Address ending 10:01. Connected 12 min."), texts(menu.pageItem))
        verify(says(menu.pageItem, "No IP address yet. Connected 1 h 20 min."), texts(menu.pageItem))
        compare(all(menu, "block")[1].label, "Block Kurinji-phone, Address ending 10:02")
        press(all(menu, "block")[1])
        var question = texts(one(menu, "blockQuestion"))
        compare(question[0], "Block Kurinji-phone?")
        verify(question.join(" ").indexOf("10.42.0.31. Address ending 10:02.") > 0, question)
    }
    function test_an_open_question_stays_when_the_list_is_read_again() {
        var menu = openPage({ state: "on", devices: [device(0), device(1)] })
        tryVerify(function () { return all(menu, "block").length === 2 })
        press(all(menu, "block")[1])
        s.devices = [device(2), device(0), device(1)]
        hs.readDevices()
        tryVerify(function () { return says(menu.pageItem, "3 connected") })
        verify(says(menu.pageItem, "Block Marutham-tab?"))
        tryCompare(one(menu, "keep"), "activeFocus", true)
    }
    function test_traffic_stopped_is_never_called_disconnected() {
        var menu = openPage({ state: "on", block: "traffic-stopped", devices: [device(0), device(1)] })
        var said = createTemporaryObject(spyC, test, { target: hs, signalName: "said" })
        tryVerify(function () { return all(menu, "block").length === 2 })
        press(one(menu, "block"))
        press(one(menu, "blockNow"))
        tryVerify(function () { return says(menu.pageItem, "Blocked, but still connected") })
        verify(says(menu.pageItem, "Its traffic is stopped. Turn the hotspot off and on to disconnect it."))
        verify(says(menu.pageItem, "10.42.0.23. Address ending 10:01."))
        verify(says(menu.pageItem, "2 connected"))
        var everything = texts(menu.pageItem).concat(said.signalArguments.map(function (a) { return a[0] }))
        verify(!everything.some(function (t) { return /disconnected|is off the|kicked/i.test(t) }), everything)
        press(one(menu, "unblockStill"))
        tryVerify(function () { return one(menu, "still") === null })
        compare(called("Unblock")[0].arguments[0], "02:00:00:00:10:01")
    }
    // On the list, but the rule failed: nobody knows whether its traffic is stopped.
    function test_rules_that_ran_out_are_not_called_stopped() {
        var menu = openPage({ state: "on", block: "traffic-stopped", devices: [device(0)] })
        tryVerify(function () { return one(menu, "block") !== null })
        press(one(menu, "block"))
        press(one(menu, "blockNow"))
        tryVerify(function () { return says(menu.pageItem, "Blocked, but still connected") })
        // Nobody renewed the rules in time. The page asks every three seconds.
        s.devices[0].stopped = false
        hs.look()
        tryVerify(function () { return says(menu.pageItem, "On the blocked list, but still connected") }, 1000, String(texts(menu.pageItem)))
        verify(says(menu.pageItem, "It is not known whether its traffic is stopped. Block it again, or turn off the hotspot."))
        s.devices[0].stopped = true
        hs.look()
        tryVerify(function () { return says(menu.pageItem, "Blocked, but still connected") })
    }
    function test_a_failed_block_does_not_say_that_traffic_is_stopped() {
        var menu = openPage({ state: "on", block: "failed", devices: [device(0)] })
        var said = createTemporaryObject(spyC, test, { target: hs, signalName: "said" })
        tryVerify(function () { return one(menu, "block") !== null })
        press(one(menu, "block"))
        press(one(menu, "blockNow"))
        tryVerify(function () { return one(menu, "still") !== null })
        verify(says(menu.pageItem, "Blocking did not finish. Try again."))
        verify(says(menu.pageItem, "On the blocked list, but still connected"), texts(menu.pageItem))
        verify(says(menu.pageItem, "It is not known whether its traffic is stopped. Block it again, or turn off the hotspot."), texts(menu.pageItem))
        // The same after coming back, when the error itself is gone.
        menu.back()
        press(one(menu, "hotspotRow").button)
        tryVerify(function () { return one(menu, "still") !== null })
        verify(!says(menu.pageItem, "Blocking did not finish. Try again."))
        var everything = texts(menu.pageItem).concat(said.signalArguments.map(function (a) { return a[0] }))
        verify(!everything.some(function (t) { return /traffic is stopped\. |^Its traffic/.test(t) && !/not known/.test(t) }), everything)
        // It can still be unblocked, and trying again tells what is true.
        verify(one(menu, "blockedRow") !== null)
        s.block = "traffic-stopped"
        compare(one(menu, "blockStill").label, "Block Kurinji-phone")
        press(one(menu, "blockStill"))
        tryVerify(function () { return says(menu.pageItem, "Its traffic is stopped. Turn the hotspot off and on to disconnect it.") })
        verify(says(menu.pageItem, "Blocked, but still connected"))
        verify(one(menu, "blockStill") === null && one(menu, "unblockStill") !== null)
        compare(called("Block").length, 2)
    }
    function test_a_block_that_failed_data() {
        return [{ tag: "OwnNetwork", text: "That device uses the address of this computer's own router. To keep it out, change the password.", offer: true },
                { tag: "ListFull", text: "64 devices are blocked, which is the most. Unblock one first.", offer: false },
                { tag: "BlockFailed", text: "Blocking did not finish. Try again.", offer: false }]
    }
    function test_a_block_that_failed(data) {
        var menu = openPage({ state: "on", devices: [device(0)], fails: { Block: data.tag } })
        tryVerify(function () { return one(menu, "block") !== null })
        press(one(menu, "block"))
        press(one(menu, "blockNow"))
        tryVerify(function () { return says(menu.pageItem, data.text) })
        compare(one(menu, "ownNetwork") !== null, data.offer)
        if (data.offer) {
            press(one(menu, "ownNetwork"))
            press(one(menu, "makeUp"))
            tryVerify(function () { return called("NewPassword").length === 1 })
        }
    }
    function test_the_device_left_before_it_was_blocked() {
        var menu = openPage({ state: "on", devices: [device(0), device(1)], fails: { Block: "NotJoined" } })
        tryVerify(function () { return one(menu, "block") !== null })
        press(one(menu, "block"))
        s.devices = [device(1)]
        press(one(menu, "blockNow"))
        tryVerify(function () { return says(menu.pageItem, "That device is not connected any more.") })
        tryVerify(function () { return says(menu.pageItem, "1 connected") })
    }
    function test_the_devices_page_and_unblocking() {
        var menu = openPage({ state: "on", devices: [device(1)], blocked: two, unblock: "after-restart" })
        tryVerify(function () { return one(menu, "blockedRow") !== null })
        press(one(menu, "blockedRow").button)
        compare(menu.page, "hotspotdevices")
        compare(menu.pageItem.title, "Devices")
        tryVerify(function () { return all(menu, "unblock").length === 2 })
        press(one(menu, "unblock"))
        tryVerify(function () { return says(menu.pageItem, "Palai-phone is unblocked") })
        verify(says(menu.pageItem, "It may be refused until you turn the hotspot off and on."))
        compare(all(menu, "unblock").length, 1)
        menu.back()
        compare(menu.page, "hotspot")
        verify(one(menu, "blockedRow").button.activeFocus)
        // The page it came from has not taken the code away.
        tryVerify(function () { return hs.code !== "" })
        wait(50)
        verify(hs.code !== "")
        menu.back()
        compare(menu.page, "wifi")
        menu.back()
        compare(menu.page, "")
    }

    // --- the name and the password ---
    function test_the_password_shows_only_when_asked_and_does_not_stay() {
        var menu = openPage({ state: "on" })
        tryVerify(function () { return hs.code !== "" })
        compare(one(menu, "hotspotPassword").text, "\u2022".repeat(12))
        compare(called("GetPassword").length, 0)
        press(one(menu, "showPassword"))
        tryCompare(one(menu, "hotspotPassword"), "text", secret)
        press(one(menu, "showPassword"))
        compare(one(menu, "hotspotPassword").text, "\u2022".repeat(12))
        press(one(menu, "showPassword"))
        tryCompare(hs, "password", secret)
        menu.reset()
        tryCompare(hs, "password", "")
        compare(hs.code, "")
    }
    function test_an_answer_that_comes_after_the_page_is_dropped() {
        var menu = openPage({ state: "on", mute: ["GetPassword"] })
        var late = null
        DBus.SessionBus.answer = function (message, reply) { if (message.member === "GetPassword") late = reply; else answer(message, reply) }
        press(one(menu, "showPassword"))
        tryVerify(function () { return late !== null })
        menu.reset()
        wait(20)
        late.done(wrap(secret))
        compare(hs.password, "")
    }
    function test_a_late_change_does_not_bring_the_password_back_data() {
        return [{ tag: "SetName", args: ["Other"], call: "setName", reopen: false }, { tag: "NewPassword", args: [], call: "newPassword", reopen: false },
                { tag: "page opened again", member: "SetName", args: ["Other"], call: "setName", reopen: true }]
    }
    function test_a_late_change_does_not_bring_the_password_back(data) {
        var menu = openPage({ state: "on" }), late = null, member = data.member || data.tag
        press(one(menu, "showPassword"))
        tryCompare(hs, "password", secret)
        DBus.SessionBus.answer = function (message, reply) { if (message.member === member) late = reply; else answer(message, reply) }
        hs[data.call].apply(hs, data.args)
        tryVerify(function () { return late !== null })
        menu.reset()
        tryVerify(function () { return !menu.pageItem })
        compare(hs.password, "")
        compare(hs.code, "")
        if (data.reopen) { menu.open("wifi"); press(one(menu, "hotspotRow").button) }
        var before = called("GetPassword").length
        late.done()
        wait(60)
        compare(called("GetPassword").length, before)
        compare(hs.password, "")
    }
    function test_a_password_hidden_during_a_change_stays_hidden_data() { return [{ tag: "hidden", again: false }, { tag: "shown again", again: true }] }
    function test_a_password_hidden_during_a_change_stays_hidden(data) {
        var menu = openPage({ state: "on" }), late = null
        press(one(menu, "showPassword"))
        tryCompare(hs, "password", secret)
        DBus.SessionBus.answer = function (message, reply) { if (message.member === "SetName") late = reply; else answer(message, reply) }
        hs.setName("Other")
        tryVerify(function () { return late !== null })
        press(one(menu, "showPassword"))
        compare(hs.password, "")
        if (data.again) { press(one(menu, "showPassword")); tryCompare(hs, "password", secret) }
        var before = called("GetPassword").length
        late.done()
        wait(60)
        compare(called("GetPassword").length, before + (data.again ? 1 : 0))
        compare(hs.password, data.again ? secret : "")
    }
    function test_changing_the_name() {
        var menu = openPage({})
        press(one(menu, "changeName"))
        var field = one(menu, "field")
        verify(field.activeFocus)
        compare(field.text, "Nizho-4821")
        compare(one(menu, "change").enabled, false)
        field.text = "Reading room"
        press(one(menu, "changePassword"))
        compare(one(menu, "field").text, "")
        press(one(menu, "changeName"))
        field = one(menu, "field")
        compare(field.text, "Nizho-4821")
        field.text = "Reading room"
        press(one(menu, "change"))
        tryCompare(one(menu, "hotspotName"), "text", "Reading room")
        tryCompare(menu.pageItem, "asking", "")
        compare(called("SetName")[0].arguments[0], "Reading room")
    }
    function test_changing_the_password() {
        var menu = openPage({ state: "on", fails: { SetPassword: "BadPassword" } })
        press(one(menu, "changePassword"))
        verify(says(menu.pageItem, "8 to 63 characters: English letters, digits and signs. This restarts the hotspot. Every device has to connect again."), texts(menu.pageItem))
        var field = one(menu, "field")
        compare(field.echoMode, TextInput.Password)
        verify(field.inputMethodHints & Qt.ImhSensitiveData)
        field.text = "short"
        keyClick(Qt.Key_Return)
        compare(called("SetPassword").length, 0)
        field.text = "new-made-up-pass"
        keyClick(Qt.Key_Return)
        tryVerify(function () { return says(menu.pageItem, "The password needs 8 to 63 characters: English letters, digits and signs.") })
        s.fails = {}
        press(one(menu, "change"))
        tryCompare(menu.pageItem, "asking", "")
    }

    // --- how it is drawn ---
    function overflow(menu) {
        var out = []
        walk(menu.pageItem, function (c) {
            if (!(c instanceof Text) || c.text === "") return
            var p = c.mapToItem(menu.pageItem, 0, 0)
            if (p.x < 15.9 || p.x + c.width > 424.1) out.push(c.text + " at " + p.x + " to " + (p.x + c.width))
            if (c.truncated && c.objectName !== "") out.push(c.text + " is cut")
        })
        return out
    }
    function test_long_and_tamil_names_fit() {
        var long = "Riverside Reading Room Community"
        var d = device(0)
        d.name = "மாடித் தோட்டம் வாசகர் வட்டம்"
        var menu = openPage({ state: "on", name: long, devices: [d, device(1)] })
        tryVerify(function () { return says(menu.pageItem, d.name) })
        verify(one(menu, "hotspotName").lineCount === 2)
        compare(overflow(menu), [])
        var pencil = one(menu, "changeName"), name = one(menu, "hotspotName")
        verify(name.mapToItem(menu, name.width, 0).x <= pencil.mapToItem(menu, 0, 0).x)
    }
    function test_a_device_name_is_not_markup_and_not_a_pattern() {
        var d = device(0)
        d.name = "<b>{n}</b> %1"
        var menu = openPage({ state: "on", devices: [d] })
        tryVerify(function () { return says(menu.pageItem, "<b>{n}</b> %1") })
        press(one(menu, "block"))
        verify(says(menu.pageItem, "Block <b>{n}</b> %1?"), texts(menu.pageItem))
    }
    function test_a_short_screen_scrolls() {
        var menu = openPage({ state: "on", devices: [device(0), device(1), device(2), device(3)] }, { maxHeight: 420 })
        tryVerify(function () { return all(menu, "block").length === 4 })
        tryCompare(menu, "height", 420)
        var last = all(menu, "block")[3]
        last.forceActiveFocus(Qt.TabFocusReason)
        tryVerify(function () { var y = last.mapToItem(menu, 0, 0).y; return y >= 0 && y + last.height <= 420 })
    }
    function test_every_control_has_a_name_and_the_keyboard_reaches_it() {
        var menu = openPage({ state: "on", devices: [device(0), device(2)], blocked: two })
        tryVerify(function () { return one(menu, "blockedRow") !== null && all(menu, "block").length === 2 })
        var want = []
        walk(menu.pageItem, function (c) { if (c instanceof P.Press && c.enabled) { verify(c.label !== "", c); want.push(c) } })
        verify(want.length >= 7, want.length)
        menu.pageItem.backButton.forceActiveFocus(Qt.TabFocusReason)
        var seen = []
        for (var i = 0; i < want.length; i++) { seen.push(test.Window.window.activeFocusItem); keyClick(Qt.Key_Tab) }
        want.forEach(function (c) { verify(seen.indexOf(c) >= 0, c.label + " is not reached") })
    }
    function test_whole_device_pixels() {
        var menu = openPage({ state: "on", devices: [device(0)] }, { t: dark })
        var dpr = test.Window.window.devicePixelRatio, page = menu.pageItem, lines = 0
        tryVerify(function () { return one(menu, "block") !== null })
        walk(page, function (c) { if (c instanceof P.Line) { lines++; fuzzyCompare(c.height * dpr, Math.round(c.height * dpr), 0.001) } })
        verify(lines > 1)
        compare(menu.height, Math.round(menu.height))
    }
}
