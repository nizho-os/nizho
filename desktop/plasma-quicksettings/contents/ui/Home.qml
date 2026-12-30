// The menu's first view (design 2026-12-23, B2): four tiles, volume and brightness, what is in use now,
// Notifications and Clipboard, and a last row with the battery, Settings, light or dark, Lock and power.
// 440 px wide and 383 px high with nothing in use, three lines. The rows for what is in use (camera and
// microphone, drives, printing, music, keyboard) sit between the sliders and the shared row, and scroll when
// the screen is too short for all of them.
//
// It only shows what the adapters (backend/) report and says what was pressed; main.qml acts. An adapter that
// is missing is null, and its control says so instead of showing a value.
//
// SPDX-License-Identifier: GPL-3.0-or-later

import QtQuick
import "Captures.js" as C
import "MenuText.js" as M
import "parts"

Item {
    id: home

    required property Theme t
    property var net: null
    property var bt: null
    property var sound: null
    property var screen: null
    property var battery: null
    property var quiet: null
    property var look: null                 // light or dark (backend/Look.qml)
    property var drives: null
    property var printing: null
    property var media: null
    property var keys: null                 // the keyboard layouts
    property var screenKeys: null           // the on-screen keyboard
    property real maxHeight: 10000
    property string phone: "unknown"        // on, off, unknown
    property string notes: ""               // the note beside Notifications
    property var captures: []               // Captures.js entries
    property bool capturesOpen: false
    property var clock: null                // formats the "since" time

    // what: settings, internet, display, battery, wifi, bluetooth, sound, permissions, notifications,
    // clipboard, lock, leave, phone, printers, screenkeyboard
    signal requested(string what)

    readonly property var kinds: C.kindsActive(captures)
    readonly property bool cable: !!net && !net.hasWifi && net.hasWired
    // While connected: what the pill in the bar says, instead of the network's name.
    readonly property string trouble: !net ? "" : net.internet === "sign-in" ? i18n("Sign-in needed")
                                    : net.internet === "no-internet" ? i18n("No internet") : ""
    readonly property bool hasBattery: !!battery && battery.present

    // The control that opens a page, for the keyboard to come back to.
    function opener(page) {
        return page === "wifi" ? (wifiTile.whole ? wifiTile.mainButton : wifiTile.arrowButton)
             : page === "bluetooth" ? bluetoothTile.arrowButton
             : page === "sound" ? soundRow.arrowButton
             : page === "display" ? screenRow.arrowButton
             : page === "battery" ? batteryButton
             : page === "notifications" ? notificationsButton
             : page === "clipboard" ? clipboardButton : null
    }

    function freeText(bytes) {
        return bytes >= 1e9 ? i18n("%1 GB free", Math.floor(bytes / 1e9)) : bytes >= 1e6 ? i18n("%1 MB free", Math.floor(bytes / 1e6)) : ""
    }

    // Where the keyboard starts: the first tile, or the next control when that one cannot be pressed.
    function firstControl() { return wifiTile.mainButton.enabled ? wifiTile.mainButton : wifiTile.mainButton.nextItemInFocusChain(true) }

    onCapturesChanged: if (captures.length === 0) capturesOpen = false

    implicitWidth: 440
    // Under the sliders: the rows in use, the shared row (61), then the last row and the border (48).
    implicitHeight: rows.y + rows.height + (rows.height > 0 ? 6 : 0) + 109
    width: implicitWidth
    height: implicitHeight

    function capturedBy(kind) {
        var mine = captures.filter(function (c) { return c.kind === kind })
        var names = mine.map(C.displayName).filter(function (n, i, all) { return all.indexOf(n) === i }).join(", ")
        return kind === "camera" ? i18n("Camera in use by %1", names)
             : kind === "microphone" ? i18n("Microphone in use by %1", names)
             : i18n("Screen shared by %1", names)
    }
    // A name the app chose itself is not something we checked.
    function unchecked(kind) { return captures.some(function (c) { return c.kind === kind && C.selfNamed(c) }) }

    function batteryTime() {
        var d = hasBattery && !battery.full && (battery.charging || !battery.pluggedIn) ? M.duration(battery.remaining) : null
        return !d ? "" : d[0] > 0 ? i18n("%1 h %2 min", d[0], d[1]) : i18n("%1 min", d[1])
    }
    // In full, for a screen reader; the battery page says the same.
    function batteryNote() {
        if (!hasBattery) return ""
        if (battery.full) return i18n("Full")
        var time = batteryTime()
        if (battery.charging) return time ? i18n("Charging, about %1 to full", time) : i18n("Charging")
        if (battery.pluggedIn) return i18n("Not charging")
        return time ? i18n("About %1 left", time) : ""
    }
    // Beside the percentage there is room for less: the battery's icon says whether it is charging.
    function batteryShort() {
        var time = batteryTime()
        return !time ? batteryNote() : battery.charging ? i18n("%1 to full", time) : i18n("About %1", time)
    }

    Grid {
        x: 16
        y: 16
        columns: 2
        columnSpacing: 8
        rowSpacing: 8

        Tile {
            id: wifiTile
            objectName: "wifi"
            t: home.t
            width: 200
            readonly property bool absent: !home.net || (!home.net.hasWifi && !home.net.hasWired)
            icon: home.cable ? "network" : absent ? "wifi-x" : home.net.wifiOn ? "wifi-high" : "wifi-slash"
            title: home.cable ? i18n("Cable") : i18n("Wi-Fi")
            detail: !home.net ? i18n("Unavailable")
                  : home.cable ? (home.net.wired ? home.trouble || i18n("Connected") : i18n("Not connected"))
                  : absent ? i18n("No adapter found")
                  : !home.net.canSwitch ? i18n("Off by a switch")
                  : !home.net.wifiOn ? i18n("Off")
                  : home.net.sharing ? i18n("Hotspot")
                  : home.net.wifiName !== "" ? home.trouble || M.plain(home.net.wifiName) || i18n("Unnamed network") : i18n("Not connected")
            on: home.cable ? home.net.wired : !absent && home.net.wifiOn
            // Without a Wi-Fi card the tile only opens the page: it never cuts the cable connection. The same while
            // the card makes the hotspot, which turning Wi-Fi off would end.
            whole: home.cable || !absent && home.net.sharing
            checkable: !whole
            dim: !home.cable && (absent || !home.net.canSwitch)
            arrow: home.cable || !dim
            arrowLabel: i18n("Wi-Fi networks")
            onToggled: home.net.setWifi(!home.net.wifiOn)
            onOpened: home.requested(home.cable ? "internet" : "wifi")
        }
        Tile {
            id: bluetoothTile
            objectName: "bluetooth"
            t: home.t
            width: 200
            readonly property bool absent: !home.bt || !home.bt.hasAdapter
            icon: absent ? "bluetooth-x" : home.bt.on ? "bluetooth" : "bluetooth-slash"
            title: i18n("Bluetooth")
            detail: !home.bt ? i18n("Unavailable") : absent ? i18n("No adapter found")
                  : !home.bt.on ? i18n("Off")
                  : home.bt.connected > 1 ? i18n("%1 devices", home.bt.connected)
                  : home.bt.connected === 1 ? home.bt.deviceName : i18n("On, no device")
            on: !absent && home.bt.on
            dim: absent
            arrow: !absent
            arrowLabel: i18n("Bluetooth devices")
            onToggled: home.bt.setOn(!home.bt.on)
            onOpened: home.requested("bluetooth")
        }
        Tile {
            objectName: "quiet"
            t: home.t
            width: 200
            icon: "minus-circle"
            title: i18n("Do Not Disturb")
            detail: !home.quiet ? i18n("Unavailable") : !home.quiet.on ? i18n("Off")
                  : home.quiet.forever ? i18n("On, until you turn it off") : i18n("On")
            on: !!home.quiet && home.quiet.on
            dim: !home.quiet
            arrow: false
            onToggled: home.quiet.toggle()
        }
        Tile {
            objectName: "phone"
            t: home.t
            width: 200
            icon: "device-mobile"
            title: i18n("Phone link")
            detail: home.phone === "unknown" ? i18n("Unavailable")
                  : home.phone === "on" ? i18n("On at home") : i18n("Off")
            on: home.phone === "on"
            dim: home.phone === "unknown"
            whole: true
            checkable: false
            mainButton.Accessible.description: i18n("Opens Settings")
            onOpened: home.requested("phone")
        }
    }

    Line { t: home.t; x: 16; y: 152; width: 408 }

    SliderRow {
        id: soundRow
        objectName: "sound"
        t: home.t
        x: 16
        y: 153
        width: 408
        icon: M.sound(home.sound)
        muteButton: true
        muted: !!home.sound && home.sound.muted
        title: home.sound && home.sound.hasOutput ? home.sound.name : i18n("Sound")
        percent: home.sound ? home.sound.percent : -1
        note: home.sound ? i18n("No sound output") : i18n("Unavailable")
        muteLabel: i18n("Mute")
        arrowLabel: i18n("Sound settings")
        onMoved: value => home.sound.setPercent(value)
        onMuteClicked: home.sound.toggleMute()
        onOpened: home.requested("sound")
    }
    // An output louder than 100 % is shown as it is. The scale stays put while the knob is being dragged.
    Binding {
        target: soundRow
        property: "maximum"
        value: Math.max(100, soundRow.percent)
        when: !soundRow.sliderItem.pressed
        restoreMode: Binding.RestoreNone
    }
    SliderRow {
        id: screenRow
        objectName: "brightness"
        t: home.t
        x: 16
        y: 213
        width: 408
        icon: "sun"
        title: !home.screen || home.screen.percent < 0 ? i18n("Brightness")
             : home.screen.internal ? i18n("Laptop screen") : home.screen.name
        percent: home.screen ? home.screen.percent : -1
        note: home.screen ? i18n("Not adjustable here") : i18n("Unavailable")
        arrowLabel: i18n("Display settings")
        onMoved: value => home.screen.setPercent(value)
        onOpened: home.requested("display")
    }

    Line { t: home.t; x: 16; y: 273; width: 408 }

    // Only what is happening now; the space is not there otherwise.
    Flickable {
        id: rows
        objectName: "rows"
        y: 274
        width: home.width
        // 383 with nothing in use; the rest of the screen is for these.
        height: Math.min(needed.height, Math.max(56, home.maxHeight - 389))
        contentHeight: needed.height
        boundsBehavior: Flickable.StopAtBounds
        interactive: contentHeight > height
        clip: true

    Column {
        id: needed
        objectName: "needed"
        x: 16
        width: 408

        Repeater {
            model: home.kinds
            delegate: Column {
                id: use
                required property string modelData
                width: 408
                MenuRow {
                    t: home.t
                    dot: C.colour(use.modelData, !home.t.dark)
                    title: home.capturedBy(use.modelData)
                    detail: home.unchecked(use.modelData) ? i18n("Name given by the app") : ""
                    arrow: home.capturesOpen ? "caret-up" : "caret-down"
                    Accessible.description: home.capturesOpen ? i18n("Hide the details") : i18n("Show the details")
                    onClicked: home.capturesOpen = !home.capturesOpen
                }
                Repeater {
                    model: home.capturesOpen ? home.captures.filter(function (c) { return c.kind === use.modelData }) : []
                    delegate: Item {
                        id: entry
                        required property var modelData
                        readonly property var info: C.row(modelData, home.clock)
                        width: 408
                        height: words.height + 8
                        Accessible.role: Accessible.StaticText
                        Accessible.name: [info.title, info.detail, info.since].filter(function (s) { return s !== "" }).join(", ")
                        Column {
                            id: words
                            x: 50
                            y: 4
                            width: 358
                            Label { width: parent.width; text: entry.info.title + (entry.info.since ? " · " + entry.info.since : ""); px: 12; color: home.t.hi }
                            Label { width: parent.width; text: entry.info.detail; px: 12; color: home.t.lo; wrapMode: Text.Wrap }
                        }
                    }
                }
            }
        }
        MenuRow {
            t: home.t
            visible: home.capturesOpen && home.kinds.length > 0
            title: i18n("App permissions")
            detail: i18n("For apps from App Library")
            onClicked: home.requested("permissions")
        }

        Repeater {
            model: home.drives ? home.drives.list : []
            delegate: NeedRow {
                id: drive
                required property var modelData
                objectName: "drive"
                t: home.t
                iconName: "usb"
                gap: 8
                title: modelData.name !== "" ? modelData.name : i18n("Removable drive")
                detail: home.drives.stuck[modelData.udi] ? i18n("Not ejected. A program may be using it.")
                      : !modelData.open ? i18n("Removable drive, not mounted")
                      : [i18n("Removable drive"), home.freeText(modelData.free)].filter(function (s) { return s !== "" }).join(", ")
                Button { objectName: "open"; t: home.t; text: i18n("Open"); onClicked: home.drives.open(drive.modelData) }
                Button { objectName: "eject"; t: home.t; visible: drive.modelData.open; iconName: "eject"; text: i18n("Eject"); onClicked: home.drives.eject(drive.modelData.udi) }
            }
        }
        MenuRow {
            objectName: "print"
            t: home.t
            visible: !!home.printing && home.printing.count > 0
            iconName: "printer"
            title: !home.printing ? "" : home.printing.busy ? i18n("Printing %1", home.printing.name) : i18n("Waiting to print %1", home.printing.name)
            detail: !home.printing ? "" : home.printing.count === 1 ? i18n("1 document in the queue")
                  : i18n("%1 documents in the queue", home.printing.count)
            onClicked: home.requested("printers")
        }
        NeedRow {
            objectName: "media"
            t: home.t
            visible: !!home.media && home.media.present
            iconName: "music-note"
            title: !home.media ? "" : home.media.named ? home.media.title : i18n("Title hidden")
            detail: !home.media ? "" : home.media.named ? home.media.detail
                  : home.media.hiddenWhy === "shared" ? i18n("The screen is shared or recorded") : i18n("Can't tell if the screen is shared")
            IconButton { objectName: "previous"; t: home.t; iconName: "skip-back"; label: i18n("Previous"); enabled: !!home.media && home.media.canBack; opacity: enabled ? 1 : 0.4; onClicked: home.media.previous() }
            IconButton { objectName: "playPause"; t: home.t; iconName: home.media && home.media.playing ? "pause" : "play"; label: home.media && home.media.playing ? i18n("Pause") : i18n("Play"); enabled: !!home.media && home.media.canToggle; opacity: enabled ? 1 : 0.4; onClicked: home.media.toggle() }
            IconButton { objectName: "next"; t: home.t; iconName: "skip-forward"; label: i18n("Next"); enabled: !!home.media && home.media.canForward; opacity: enabled ? 1 : 0.4; onClicked: home.media.next() }
        }
        NeedRow {
            objectName: "keyboard"
            t: home.t
            visible: !!home.keys && home.keys.several
            iconName: "keyboard"
            title: i18n("Keyboard")
            Segmented {
                objectName: "layouts"
                t: home.t
                width: home.keys && home.keys.options.length > 2 ? 270 : 200
                options: home.keys ? home.keys.options : []
                current: home.keys ? String(home.keys.at) : ""
                onPicked: key => home.keys.pick(Number(key))
            }
        }
        MenuRow {
            objectName: "screenKeyboard"
            t: home.t
            visible: !!home.screenKeys && home.screenKeys.needed
            iconName: "keyboard"
            title: i18n("Show the on-screen keyboard")
            onClicked: home.requested("screenkeyboard")
        }
    }
    }

    Connections {
        target: home.Window.window
        ignoreUnknownSignals: true
        function onActiveFocusItemChanged() {
            var item = home.Window.window.activeFocusItem
            for (var up = item; up; up = up.parent) {
                if (up !== needed) continue
                var top = item.mapToItem(needed, 0, 0).y
                if (top < rows.contentY) rows.contentY = top
                else if (top + item.height > rows.contentY + rows.height) rows.contentY = top + item.height - rows.height
                return
            }
        }
    }

    Item {
        id: bottom
        y: rows.y + rows.height + (rows.height > 0 ? 6 : 0)
        width: 440
        height: 109

        HalfButton {
            id: notificationsButton
            objectName: "notifications"
            t: home.t
            x: 16
            y: 8
            width: 200
            iconName: "bell"
            title: i18n("Notifications")
            note: home.notes
            onClicked: home.requested("notifications")
        }
        HalfButton {
            id: clipboardButton
            objectName: "clipboard"
            t: home.t
            x: 224
            y: 8
            width: 200
            iconName: "clipboard-text"
            title: i18n("Clipboard")
            onClicked: home.requested("clipboard")
        }

        Line { t: home.t; x: 16; y: 60; width: 408 }

        // The last row: the battery when there is one, else All settings with its name.
        Press {
            id: batteryButton
            objectName: "battery"
            visible: home.hasBattery
            x: 16
            y: 65
            width: home.look ? 226 : 270
            height: 40
            label: home.hasBattery ? i18n("Battery %1%", home.battery.percent) + ". " + home.batteryNote() : ""
            onClicked: home.requested("battery")
            Rectangle { anchors.fill: parent; radius: 8; color: batteryButton.hovered ? home.t.btn : "transparent" }
            Icon {
                x: 6
                anchors.verticalCenter: parent.verticalCenter
                name: home.hasBattery ? M.battery(home.battery) : ""
                size: 20
                color: M.low(home.battery) ? home.t.warn : home.t.hi
            }
            Row {
                x: 50
                anchors.verticalCenter: parent.verticalCenter
                spacing: 8
                Label { id: percentText; text: home.hasBattery ? home.battery.percent + "%" : ""; font.weight: Font.Medium; font.features: ({ "tnum": 1 }); color: home.t.hi }
                Label {
                    id: noteText
                    objectName: "batteryNote"
                    readonly property real room: batteryButton.width - 50 - percentText.width - 36
                    readonly property string time: home.batteryTime()
                    visible: text !== ""
                    anchors.verticalCenter: percentText.verticalCenter
                    width: Math.min(implicitWidth, room)
                    // Too long in this language: the time alone, and no time rather than a cut one.
                    text: time === "" || shortSize.advanceWidth <= room ? home.batteryShort() : timeSize.advanceWidth <= room ? time : ""
                    TextMetrics { id: shortSize; font: noteText.font; text: home.batteryShort() }
                    TextMetrics { id: timeSize; font: noteText.font; text: noteText.time }
                    px: 12
                    color: home.t.lo
                }
                Icon { anchors.verticalCenter: percentText.verticalCenter; name: "caret-right"; size: 14; color: home.t.lo }
            }
            FocusRing { t: home.t; visible: batteryButton.visualFocus }
        }
        Press {
            id: allSettings
            objectName: "allSettings"
            visible: !home.hasBattery
            x: 16
            y: 65
            width: 270
            height: 40
            label: i18n("All settings")
            onClicked: home.requested("settings")
            Rectangle { anchors.fill: parent; radius: 8; color: allSettings.hovered ? home.t.btn : "transparent" }
            Icon { x: 6; anchors.verticalCenter: parent.verticalCenter; name: "gear-six"; size: 20; color: home.t.hi }
            Label { x: 50; anchors.verticalCenter: parent.verticalCenter; text: allSettings.label; font.weight: Font.Medium; color: home.t.hi }
            FocusRing { t: home.t; visible: allSettings.visualFocus }
        }
        Row {
            id: lastButtons
            anchors.right: parent.right
            anchors.rightMargin: 18
            y: 65
            spacing: 4
            IconButton {
                objectName: "gear"
                visible: home.hasBattery
                t: home.t
                iconName: "gear-six"
                label: i18n("All settings")
                onClicked: home.requested("settings")
            }
            IconButton {
                id: lookButton
                objectName: "look"
                visible: !!home.look
                t: home.t
                iconName: "circle-half"
                label: home.look && home.look.dark ? i18n("Switch to light") : i18n("Switch to dark")
                above: true
                roomLeft: lastButtons.x + x - 8
                roomRight: home.width - 8 - lastButtons.x - x - width
                onClicked: home.look.turn()
            }
            IconButton {
                objectName: "lock"
                t: home.t
                iconName: "lock-key"
                label: i18n("Lock screen")
                onClicked: home.requested("lock")
            }
            IconButton {
                objectName: "leave"
                t: home.t
                iconName: "power"
                label: i18n("Shut down, restart or log out")
                onClicked: home.requested("leave")
            }
        }
    }
}
