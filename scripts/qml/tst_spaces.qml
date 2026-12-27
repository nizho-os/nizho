import QtQuick
import QtTest
import org.kde.plasma.workspace.dbus as DBus
import "../../desktop/plasma-spaces/contents/ui" as Spaces

// The top bar's desktop switcher: a click on a peak has to reach KWin.
TestCase {
    name: "Spaces"
    when: windowShown
    visible: true
    width: 200
    height: 60

    Spaces.Go { id: go }
    Spaces.Ridge { id: ridge; count: 3; current: 0; width: implicitWidth; height: 36; onActivated: function (index) { go.to(index) } }

    function init() { DBus.SessionBus.calls = [] }

    function test_a_click_on_a_peak_asks_kwin_for_that_desktop_data() {
        return [{ tag: "first", index: 0 }, { tag: "second", index: 1 }, { tag: "third", index: 2 }]
    }
    function test_a_click_on_a_peak_asks_kwin_for_that_desktop(row) {
        mouseClick(ridge, 3 + row.index * ridge.slot + ridge.slot / 2, 18)
        compare(DBus.SessionBus.calls.length, 1)
        const call = DBus.SessionBus.calls[0]
        compare([call.service, call.path, call.iface, call.member, call.signature].join(" "),
                "org.kde.KWin /KWin org.kde.KWin setCurrentDesktop (i)")
        compare(call.arguments.length, 1)
        compare(call.arguments[0], row.index + 1)
    }
}
