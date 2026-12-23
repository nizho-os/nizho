import QtQuick
import QtTest
import "../../desktop/plasma-quicksettings/contents/ui" as M
import "../../desktop/plasma-quicksettings/contents/ui/parts" as P
import "../../desktop/plasma-quicksettings/contents/ui/backend" as B

// The menu without a pointer: where focus starts, Tab and Esc, and a name for every control on every page.
TestCase {
    id: test
    name: "MenuKeyboard"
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
    Component { id: btC; B.Bluetooth {} }
    Component { id: soundC; B.Sound {} }
    Component { id: screenC; B.Brightness {} }
    Component { id: batteryC; B.Battery {} }
    Component { id: quietC; B.Quiet {} }
    Component { id: notesC; B.Notes {} }
    Component { id: clipsC; B.Clipboard {} }
    Component { id: menuC; M.Menu { t: light; animate: false; maxHeight: 850; phone: "off" } }
    Component { id: barC; M.BarButton { ink: "white"; warn: "orange"; focusColor: "green"; label: "Quick settings" } }

    function make(extra) {
        var given = { net: createTemporaryObject(netC, test), bt: createTemporaryObject(btC, test),
            sound: createTemporaryObject(soundC, test), screen: createTemporaryObject(screenC, test),
            battery: createTemporaryObject(batteryC, test), quiet: createTemporaryObject(quietC, test),
            notes: createTemporaryObject(notesC, test), clips: createTemporaryObject(clipsC, test) }
        var menu = createTemporaryObject(menuC, test, Object.assign(given, extra || {}))
        wait(50)
        return menu
    }
    function focused() { return test.Window.window.activeFocusItem }
    function inside(item, parent) {
        for (var up = item; up; up = up.parent) if (up === parent) return true
        return false
    }
    function walk(item, visit) {
        for (var i = 0; i < item.children.length; i++) {
            var c = item.children[i]
            if (!c.visible || !c.enabled) continue
            visit(c)
            walk(c, visit)
        }
    }

    function test_focus_starts_on_the_first_tile() {
        var menu = make()
        menu.focusFirst(true)
        compare(focused().label, "Wi-Fi: Kaveri-5G")
        verify(focused().visualFocus, "opened by keyboard: the ring shows")
        menu.focusFirst(false)
        verify(!focused().visualFocus, "opened by pointer: no ring")
    }
    function test_focus_skips_a_tile_that_cannot_be_pressed() {
        var menu = make({ net: null })
        menu.focusFirst(true)
        compare(focused().label, "Bluetooth: 2 devices")
    }

    function test_every_control_has_a_name_data() {
        return ["", "wifi", "bluetooth", "sound", "battery", "display", "notifications", "clipboard"]
            .map(function (p) { return { tag: p || "first view", page: p } })
    }
    function test_every_control_has_a_name(data) {
        var menu = make()
        if (data.page !== "") { menu.open(data.page); wait(50) }
        var view = data.page === "" ? menu.homeItem : menu.pageItem
        var unnamed = [], controls = 0
        walk(view, function (c) {
            if (!(c.activeFocusOnTab || (c.focusPolicy & Qt.TabFocus) === Qt.TabFocus)) return
            controls++
            if (!c.Accessible.name) unnamed.push(String(c) + " " + c.objectName)
        })
        verify(controls > 1, "controls found: " + controls)
        compare(unnamed, [])
    }

    function test_tab_stays_on_the_open_page_and_esc_returns_data() {
        return ["wifi", "bluetooth", "sound", "battery", "display", "notifications", "clipboard"]
            .map(function (p) { return { tag: p, page: p } })
    }
    function test_tab_stays_on_the_open_page_and_esc_returns(data) {
        var menu = make()
        var opener = menu.homeItem.opener(data.page)
        verify(opener !== null)
        opener.forceActiveFocus(Qt.TabFocusReason)
        keyClick(data.page === "wifi" && opener.checkable ? Qt.Key_Tab : Qt.Key_Space)
        if (menu.page !== data.page) { opener.forceActiveFocus(Qt.TabFocusReason); keyClick(Qt.Key_Return) }
        compare(menu.page, data.page)
        wait(50)
        compare(focused(), menu.pageItem.backButton)
        verify(focused().visualFocus)
        var round = false
        for (var i = 0; i < 40 && !round; i++) {
            keyClick(Qt.Key_Tab)
            verify(inside(focused(), menu.pageItem), "Tab left the page at " + focused())
            round = focused() === menu.pageItem.backButton
        }
        verify(round, "Tab never came back to Back")
        keyClick(Qt.Key_Escape)
        compare(menu.page, "")
        compare(focused(), opener)
    }

    function test_arrows_change_a_slider() {
        var menu = make()
        var slider = null
        walk(menu.homeItem, function (c) { if (c.objectName === "sound") slider = c.sliderItem })
        slider.forceActiveFocus(Qt.TabFocusReason)
        keyClick(Qt.Key_Right)
        compare(menu.sound.percent, 69)
    }

    function test_nothing_moves_when_animations_are_off() {
        var menu = make()
        menu.open("sound")
        compare(menu.homeItem.x, -440)
        compare(menu.pageItem.parent.x, 0)
        menu.back()
        compare(menu.homeItem.x, 0)
    }

    function test_the_bar_button_says_the_states() {
        var bar = createTemporaryObject(barC, test, { net: createTemporaryObject(netC, test),
            sound: createTemporaryObject(soundC, test), battery: createTemporaryObject(batteryC, test) })
        bar.sound.setPercent(64)
        compare(bar.Accessible.name, "Quick settings")
        compare(bar.Accessible.description, "Wi-Fi: Kaveri-5G. Volume 64%. Battery 72%")
        bar.caps = true
        bar.layoutCode = "TA"
        bar.sound.toggleMute()
        compare(bar.Accessible.description, "Wi-Fi: Kaveri-5G. Sound muted. Battery 72%. Caps Lock on. Keyboard layout TA")
    }
}
