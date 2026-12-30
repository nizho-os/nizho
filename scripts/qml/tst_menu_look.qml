import QtQuick
import QtTest
import "../../desktop/plasma-quicksettings/contents/ui" as M
import "../../desktop/plasma-quicksettings/contents/ui/parts" as P
import "../../desktop/plasma-quicksettings/contents/ui/backend" as B
import "look-cases.js" as Looks

// The light and dark button in the menu's last row (still of 29 December 2026), and the battery's words beside it.
TestCase {
    id: test
    name: "MenuLook"
    when: windowShown
    width: 460
    height: 420
    visible: true

    // Another language: { English text: its translation }.
    property var words: ({})
    function i18n(text) {
        text = words[text] || text
        for (var i = 1; i < arguments.length; i++) text = text.replace("%" + i, arguments[i])
        return text
    }

    P.Theme { id: light; dark: false }
    Component { id: lookC; B.Look {} }
    Component { id: homeC; M.Home { t: light; phone: "off" } }
    Component { id: spyC; SignalSpy {} }

    readonly property var laptop: ({ present: true, full: false, charging: false, pluggedIn: false, percent: 72, remaining: 190 * 60000 })
    function battery(extra) { return Object.assign({}, laptop, extra) }
    function named(item, name) {
        for (var i = 0; i < item.children.length; i++) {
            var c = item.children[i]
            if (!c.visible) continue
            if (c.objectName === name) return c
            var inside = named(c, name)
            if (inside) return inside
        }
        return null
    }
    function make(bat, ground) {
        var look = createTemporaryObject(lookC, test, { ground: ground || "#f6f7f9" })
        var home = createTemporaryObject(homeC, test, { look: look, battery: bat })
        waitForRendering(home)
        return home
    }
    function box(home, item) { var p = item.mapToItem(home, 0, 0); return { x: p.x, y: p.y, w: item.width, h: item.height } }
    function cleanup() { words = {}; mouseMove(test, 1, 1) }

    function test_light_or_dark_is_the_colour_on_the_screen_as_in_settings() {
        for (var c of Looks.CASES) {
            var v = c.colour.split(",")
            var look = createTemporaryObject(lookC, test, { ground: Qt.rgba(v[0] / 255, v[1] / 255, v[2] / 255, 1) })
            compare(look.dark, !c.light, c.colour)
        }
    }

    function test_it_says_what_a_click_does_and_only_after_the_colours_changed_the_other() {
        var home = make(laptop), button = named(home, "look"), asked = createTemporaryObject(spyC, test, { target: home.look, signalName: "wanted" })
        compare(button.label, "Switch to dark")
        compare(button.Accessible.name, "Switch to dark")
        mouseClick(button)
        compare(asked.signalArguments[0][0], "dark")
        compare(button.label, "Switch to dark")            // nothing on the screen has changed yet
        home.look.ground = "#17191d"
        compare(button.label, "Switch to light")
        compare(button.Accessible.name, "Switch to light")
        mouseClick(button)
        compare(asked.signalArguments[1][0], "light")
    }

    function test_twenty_quick_clicks_are_one_switch() {
        var home = make(laptop), button = named(home, "look"), asked = createTemporaryObject(spyC, test, { target: home.look, signalName: "wanted" })
        for (var i = 0; i < 20; i++) mouseClick(button)
        compare(asked.count, 1)
        // Changed somewhere else meanwhile: the next click counts.
        home.look.ground = "#17191d"
        mouseClick(button)
        compare(asked.count, 2)
    }

    function test_a_switch_that_did_not_happen_can_be_asked_for_again() {
        var home = make(laptop), button = named(home, "look"), asked = createTemporaryObject(spyC, test, { target: home.look, signalName: "wanted" })
        findChild(home.look, "patience").interval = 50
        mouseClick(button)
        tryCompare(home.look, "asked", "")
        compare(button.label, "Switch to dark")
        mouseClick(button)
        compare([asked.signalArguments[0][0], asked.signalArguments[1][0]], ["dark", "dark"])
    }

    function test_the_keyboard_reaches_and_presses_it() {
        var home = make(laptop), button = named(home, "look"), asked = createTemporaryObject(spyC, test, { target: home.look, signalName: "wanted" })
        named(home, "gear").forceActiveFocus(Qt.TabFocusReason)
        keyClick(Qt.Key_Tab)
        verify(button.activeFocus)
        verify(named(button, "tip"))
        keyClick(Qt.Key_Space)
        compare(asked.count, 1)
        home.look.ground = "#17191d"
        keyClick(Qt.Key_Return)
        compare(asked.count, 2)
        keyClick(Qt.Key_Tab)
        verify(named(home, "lock").activeFocus)
    }

    function test_its_name_is_above_it_in_the_menu_and_over_no_other_button_data() {
        return [{ tag: "laptop", bat: laptop }, { tag: "no battery", bat: null },
                { tag: "Tamil", bat: laptop, to: "இருண்ட தோற்றத்திற்கு மாற்று" }, { tag: "German", bat: laptop, to: "Zum dunklen Erscheinungsbild wechseln" },
                { tag: "far too long", bat: laptop, to: "Switch everything on this computer over to the dark look, and leave it like that until it is changed back" }]
    }
    function test_its_name_is_above_it_in_the_menu_and_over_no_other_button(data) {
        if (data.to) words = { "Switch to dark": data.to }
        var home = make(data.bat), button = named(home, "look")
        mouseMove(button, 20, 20)
        tryVerify(function () { return named(button, "tip") !== null })
        var tip = box(home, named(button, "tip")), own = box(home, button)
        verify(tip.y + tip.h <= own.y, "over the button")
        verify(tip.x >= 8 && tip.x + tip.w <= home.width - 8, "out of the menu: " + tip.x + " " + tip.w)
        compare(tip.x, Math.round(tip.x))
        for (var name of ["battery", "allSettings", "gear", "lock", "leave"]) {
            var other = named(home, name)
            if (other) verify(tip.y + tip.h <= box(home, other).y, "over " + name)
        }
        // The word on the button above it stays readable.
        verify(tip.y >= box(home, named(home, "clipboard")).y + 32)
    }

    function test_the_other_buttons_stand_free_of_it_data() { return [{ tag: "laptop", bat: laptop }, { tag: "no battery", bat: null }] }
    function test_the_other_buttons_stand_free_of_it(data) {
        var home = make(data.bat), row = [], end = 0
        for (var name of ["battery", "allSettings", "gear", "look", "lock", "leave"]) { var b = named(home, name); if (b) row.push(box(home, b)) }
        compare(row.length, data.bat ? 5 : 4)
        for (var b of row) { verify(b.x >= end, b.x + " < " + end); end = b.x + b.w }
        compare(end, 422)
    }

    function test_the_battery_says_it_shorter_here_and_in_full_to_a_screen_reader() {
        var home = make(laptop)
        compare(named(home, "batteryNote").text, "About 3 h 10 min")
        compare(named(home, "battery").Accessible.name, "Battery 72%. About 3 h 10 min left")
        home = make(battery({ charging: true, pluggedIn: true, remaining: 80 * 60000 }))
        compare(named(home, "batteryNote").text, "1 h 20 min to full")
        compare(named(home, "battery").Accessible.name, "Battery 72%. Charging, about 1 h 20 min to full")
        home = make(battery({ charging: true, pluggedIn: true, remaining: 0 }))
        compare(named(home, "batteryNote").text, "Charging")
        home = make(battery({ pluggedIn: true }))
        compare(named(home, "batteryNote").text, "Not charging")
        home = make(battery({ full: true, pluggedIn: true, percent: 100 }))
        compare(named(home, "batteryNote").text, "Full")
    }

    function test_a_time_is_never_cut_data() {
        var de = { "%1 h %2 min": "%1 Std. %2 Min.", "About %1": "Noch etwa %1", "%1 to full": "%1 bis vollständig geladen" }
        var ta = { "%1 h %2 min": "%1 மணிநேரம் %2 நிமிடங்கள்", "About %1": "சுமார் %1", "%1 to full": "முழுமையாக சார்ஜ் ஆக %1" }
        return [{ tag: "100 percent, long", percent: 100, minutes: 23 * 60 + 58 }, { tag: "100 percent, charging", percent: 100, minutes: 13 * 60 + 45, charging: true },
                { tag: "German", words: de, percent: 72, minutes: 190 }, { tag: "German, charging", words: de, percent: 100, minutes: 13 * 60 + 45, charging: true },
                { tag: "Tamil", words: ta, percent: 72, minutes: 190 }, { tag: "Tamil, charging", words: ta, percent: 100, minutes: 13 * 60 + 45, charging: true }]
    }
    function test_a_time_is_never_cut(data) {
        words = data.words || {}
        var home = make(battery({ percent: data.percent, remaining: data.minutes * 60000, charging: !!data.charging, pluggedIn: !!data.charging }))
        var note = named(home, "batteryNote"), button = named(home, "battery")
        if (note) verify(!note.truncated, note.text + " is cut at " + note.width)
        verify(button.Accessible.name.indexOf(String(Math.floor(data.minutes / 60))) > 0)
    }
}
