import QtQuick
import QtTest
import "../../desktop/plasma-statuspill/contents/ui" as Pill

// The menu of the bar's clock offers no other clocks; the other widgets keep that entry.
TestCase {
    name: "ClockMenu"

    component Applet: QtObject {
        property string pluginName
        property QtObject action: QtObject { property bool visible: false }
        function internalAction(name) { return name === "alternatives" ? action : null }
    }
    Applet { id: clock; pluginName: "org.kde.plasma.digitalclock" }
    Applet { id: tray; pluginName: "org.kde.plasma.systemtray" }
    Component { id: menuC; Pill.ClockMenu {} }

    function test_only_the_clock() {
        const menu = createTemporaryObject(menuC, this)
        menu.applets = [tray, clock, null]
        compare(menu.count, 1)
        // What Plasma does each time before a menu opens.
        for (let i = 0; i < 2; i++) {
            clock.action.visible = true
            tray.action.visible = true
            verify(!clock.action.visible)
            verify(tray.action.visible)
            tray.action.visible = false
        }
        menu.applets = []
        compare(menu.count, 0)
    }
}
