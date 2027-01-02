import QtQuick
import "Icons.js" as Icons

// The computer now: the battery and its last hours, sound and screen to set, what uses the memory, and processor and
// network with their last half minute.
Page {
    id: page
    readonly property var computer: shell.computer
    Readings { id: sys; shell: page.shell }
    readonly property var readings: sys
    Loader { id: screenLoader; source: sys.dir && sys.dir + "/backend/Brightness.qml" }
    readonly property var screen: screenLoader.item
    readonly property bool hasScreen: !!screen && screen.percent >= 0

    // apps and battery hours: not before the page is there, and not after it (processor and network: Shell.qml)
    property bool asked: false
    function ask(on) { if (computer && on !== asked) { asked = on; computer.look(on) } }
    onShowingChanged: if (showing) ask(true)
    Component.onCompleted: ask(true)
    Component.onDestruction: ask(false)

    function focusFirst() {
        var first = sys.hasSound ? sound : hasScreen ? light : null
        if (first) first.forceActiveFocus(Qt.TabFocusReason)
        return !!first
    }

    // Three columns; on a narrow screen the third one is left out. A computer without a battery has two, half the
    // page each.
    readonly property bool three: sys.hasBattery && width >= 860
    readonly property real columnW: sys.hasBattery ? 220 : (width - 72) / 2
    readonly property real lastX: sys.hasBattery ? width - 24 - columnW : 24
    readonly property real middleX: three ? lastX - 24 - columnW : width - 24 - columnW

    // names and icons of apps while the screen is shared: Look.hideApps
    readonly property bool plain: look.hideApps.system && !!shell.media && !!shell.media.hidden

    component Words: Text { textFormat: Text.PlainText; color: page.look.ink2; font.pixelSize: 12; font.features: { "tnum": 1 } }
    component Hair: Rect { shell: page.shell; height: 1 / page.shell.dpr; color: page.look.hair }

    function batteryNote(it, d) {
        var time = !d ? "" : d[0] > 0 ? d[0] + " h " + d[1] + " min" : d[1] + " min"
        if (it.full) return "Full"
        if (it.charging) return time ? "Charging, full in about " + time : "Charging"
        if (it.pluggedIn) return "Plugged in, not charging"
        return time ? "About " + time + " left" : "On battery"
    }
    // received bytes a second, in [number, unit]
    function speed(rate) { return rate >= 1e6 ? [(rate / 1e6).toFixed(1), "MB/s"] : [Math.round(rate / 1e3), "kB/s"] }
    function gb(bytes) { return (bytes / 1e9).toFixed(1).replace(/\.0$/, "") }

    // ---- battery ----
    Item {
        id: battery
        visible: sys.hasBattery
        width: page.s(page.middleX - 22); height: page.height
        readonly property var it: sys.battery
        readonly property string note: sys.hasBattery ? page.batteryNote(it, sys.menu.duration(it.remaining)) : ""
        BatteryDay {
            shell: page.shell
            width: parent.width; height: parent.height
            record: page.computer ? page.computer.charge : []
            level: sys.hasBattery ? battery.it.percent : 0
            charging: sys.hasBattery && battery.it.charging
        }
        Text {
            id: percent
            x: page.s(parent.width - 36 - width); y: page.s(8)
            textFormat: Text.PlainText
            text: (sys.hasBattery ? battery.it.percent : 0) + " %"
            color: sys.low ? page.look.warn : page.look.ink
            font.family: page.look.serif
            font.pixelSize: 44
            Accessible.name: "Battery " + text + ". " + battery.note
        }
        Words { x: page.s(parent.width - 36 - width); y: page.s(64); text: battery.note }
    }

    // ---- sound, screen, memory ----
    Item {
        x: page.s(page.middleX); width: page.s(page.columnW); height: page.height
        VolumeBar {
            id: sound
            shell: page.shell
            sys: page.readings
            y: page.s(page.hasScreen ? 24 : 48); width: parent.width     // one alone stands in the middle
        }
        BrightnessBar {
            id: light
            shell: page.shell
            screen: page.screen
            y: page.s(sys.hasSound ? 72 : 48); width: parent.width
        }
        Hair { y: page.s(128); width: parent.width; visible: sys.hasSound || page.hasScreen }
        Words { y: page.s(140); text: "Memory" }
        Words {
            x: page.s(parent.width - width); y: page.s(140)
            text: page.computer && page.computer.memoryTotal > 0 ? page.gb(page.computer.memoryUsed) + " of " + page.gb(page.computer.memoryTotal) + " GB" : ""
        }
        Repeater {
            id: apps
            model: page.computer ? page.computer.apps : []
            Item {
                id: app
                required property int index
                required property var modelData
                readonly property real most: apps.model[0].bytes
                y: page.s(168 + 34 * index); width: parent.width; height: page.s(26)
                Accessible.role: Accessible.StaticText
                Accessible.name: (page.plain ? "An app" : modelData.name) + ", " + size.text
                Image {
                    id: picture
                    width: page.s(24); height: page.s(24)
                    sourceSize: Qt.size(Math.round(24 * page.shell.dpr), Math.round(24 * page.shell.dpr))
                    source: app.modelData.icon !== "" && !page.plain ? "image://app-icon/" + app.modelData.icon : ""
                    fillMode: Image.PreserveAspectFit
                    visible: status === Image.Ready && implicitWidth > 1
                }
                Icon { shell: page.shell; visible: !picture.visible; x: page.s(2); y: page.s(2); size: 20; path: Icons.appWindow; color: page.look.ink2 }
                Rect { shell: page.shell; x: page.s(36); y: page.s(9); width: Math.max(page.s(2), page.s((page.columnW - 112) * app.modelData.bytes / app.most)); height: page.s(6); color: page.look.blend(0.82) }
                Words { id: size; x: page.s(parent.width - width); y: page.s(4); text: app.modelData.bytes < 1e8 ? Math.round(app.modelData.bytes / 1e6) + " MB" : (app.modelData.bytes / 1e9).toFixed(1) + " GB"; color: page.look.ink }
            }
        }
    }

    // ---- processor, network ----
    component Value: Item {
        id: value
        property string number
        property string unit
        width: big.width + 5 + small.width; height: big.height
        visible: number !== ""
        Text { id: big; textFormat: Text.PlainText; text: value.number; color: page.look.ink; font.family: page.look.serif; font.pixelSize: 24; font.features: { "tnum": 1 } }
        Words { id: small; x: page.s(big.width + 5); y: page.s(big.baselineOffset - baselineOffset); text: value.unit; font.pixelSize: 13 }
    }
    component Name: Text { textFormat: Text.PlainText; color: page.look.ink; font.pixelSize: 13; font.weight: Font.Medium; elide: Text.ElideRight }
    Item {
        id: last
        visible: page.three || !sys.hasBattery
        x: page.s(page.lastX); width: page.s(page.columnW); height: page.height
        Name { y: page.s(24); text: "CPU"; Accessible.name: "CPU " + cpu.number + " percent" }
        Value {
            id: cpu
            x: page.s(last.width - width); y: page.s(10)
            number: page.computer && page.computer.cpu >= 0 ? Math.round(100 * page.computer.cpu) : ""
            unit: "%"
        }
        HalfMinute { shell: page.shell; y: page.s(50); width: last.width; height: page.s(48); values: page.computer ? page.computer.cpuLine : [] }

        Hair { y: page.s(128); width: last.width }
        readonly property bool online: sys.hasNetwork && (sys.net.wired || sys.net.wifiName !== "")
        Icon { shell: page.shell; visible: sys.hasNetwork; y: page.s(151); size: 18; path: Icons.byName[sys.networkIcon] || ""; color: page.look.ink }
        Name {
            x: page.s(sys.hasNetwork ? 26 : 0); y: page.s(152)
            width: (speed.visible ? speed.x - 8 : last.width) - x
            // the network's own name, but not while the screen is shared
            text: !sys.hasNetwork ? "Network" : sys.net.wired ? "Cable" : sys.net.wifiName === "" ? sys.networkNote : page.shell.media.hidden ? "Wi-Fi" : sys.net.wifiName
            Accessible.name: text + (speed.visible ? ", receives " + speed.now.join(" ") : "")
        }
        Value {
            id: speed
            readonly property var now: page.computer && page.computer.netRate >= 0 && last.online ? page.speed(page.computer.netRate) : []
            x: page.s(last.width - width); y: page.s(138)
            number: now.length ? "\u2193 " + now[0] : ""
            unit: now.length ? now[1] : ""
        }
        HalfMinute {
            shell: page.shell
            y: page.s(180); width: last.width; height: page.s(48)
            visible: !place.visible
            values: page.computer && last.online ? page.computer.netLine : []
            most: Math.max(1e5, Math.max.apply(null, values || []))
        }
        // no connection: there is nothing to measure. Not in the first moment, before the network has answered.
        property bool offline: false
        Timer { interval: 600; running: page.showing && sys.hasNetwork && !last.online; onTriggered: last.offline = true }
        onOnlineChanged: if (online) offline = false
        Dashes { id: place; shell: page.shell; visible: last.offline; y: page.s(180); width: last.width; height: page.s(48); color: page.look.rail }
    }
}
