import QtQuick
import "Icons.js" as Icons

// The tab after a push while nothing plays: time, date, network, sound, battery. What the computer has no
// part for is left out. No network name in here, so there is nothing to hide while the screen is shared.
Item {
    id: tab
    property var shell
    readonly property var look: shell.look
    function s(v) { return Math.round(v * shell.dpr) / shell.dpr }
    width: 2 * shell.geo.tabHalfW
    height: shell.geo.tideDepth
    Clock { id: clock }
    Readings { id: sys; shell: tab.shell }

    readonly property color batteryInk: sys.low ? look.warn : look.ink
    Accessible.role: Accessible.Grouping
    Accessible.name: [clock.time, clock.longDay, sys.networkNote,
                      sys.hasSound ? (sys.sound.muted ? "sound off" : "sound " + sys.sound.percent + " percent") : "",
                      sys.hasBattery ? (sys.low ? "battery low, " : "battery ") + sys.battery.percent + " percent" : ""].filter(function (t) { return t !== "" }).join(", ")

    // The icons stand at the right wall; without a battery they move up to it.
    readonly property real batteryX: 228
    readonly property real soundX: sys.hasBattery ? 202 : 266
    readonly property real networkX: soundX - (sys.hasSound ? 26 : 0)
    // the date ends before the icons, and 12 px before the dots of camera, microphone and screen
    readonly property real dateEnd: Math.min((sys.hasNetwork ? networkX : sys.hasSound ? soundX : sys.hasBattery ? batteryX : 294) - 10,
                                             shell.dots > 0 ? shell.geo.tabHalfW - (14 * shell.dots - 6) / 2 - 12 : 1000)

    component Words: Text { y: tab.s(15 - height / 2); textFormat: Text.PlainText; color: tab.look.ink; font.features: { "tnum": 1 }; Accessible.ignored: true }

    Words {
        id: time
        x: tab.s(16)
        text: clock.time
        font.pixelSize: 14
        font.weight: Font.DemiBold
    }
    Words {
        id: date
        x: tab.s(Math.max(64, 16 + time.implicitWidth + 14))
        visible: x + implicitWidth <= tab.dateEnd     // the date goes when there is no room, the time never
        text: clock.day
        color: tab.look.ink2
        font.pixelSize: 13
    }
    Icon { visible: sys.hasNetwork; x: tab.s(tab.networkX); y: tab.s(7); size: tab.s(16); path: Icons.byName[sys.networkIcon] || ""; color: tab.look.ink }
    Icon { visible: sys.hasSound; x: tab.s(tab.soundX); y: tab.s(7); size: tab.s(16); path: Icons.byName[sys.soundIcon] || ""; color: tab.look.ink }
    Icon { visible: sys.hasBattery; x: tab.s(tab.batteryX); y: tab.s(6); size: tab.s(18); path: Icons.byName[sys.batteryIcon] || ""; color: tab.batteryInk }
    Words {
        visible: sys.hasBattery
        x: tab.s(253)
        text: sys.hasBattery ? sys.battery.percent + "%" : ""
        color: tab.batteryInk
        font.pixelSize: 13
        font.weight: sys.low ? Font.DemiBold : Font.Normal
    }
}
