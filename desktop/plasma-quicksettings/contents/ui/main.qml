/*
    The top bar menu (design 2026-12-23, B2): one button for the network, sound and battery, and the view it
    opens with Wi-Fi, Bluetooth, Do Not Disturb, phone link, volume and brightness.

    Values come from Plasma's own services through backend/, one adapter per module, each loaded on its own so
    that a module that is missing only takes its own control with it. A control whose hardware is missing says
    so and cannot be pressed. Programs are started only by backend/Commands.qml.

    When something is using the camera, microphone or screen, a row in the menu says which; the list comes from
    nizho-privacy-dots (read-only) and is empty, not "nobody", when that service isn't running.

    SPDX-License-Identifier: GPL-3.0-or-later
*/

import QtQuick
import QtQuick.Layouts
import org.kde.plasma.plasmoid
import org.kde.plasma.core as PlasmaCore
import org.kde.kirigami as Kirigami
import org.kde.ksvg as KSvg
import "MenuText.js" as M
import "backend"
import "parts"

PlasmoidItem {
    id: root

    preferredRepresentation: compactRepresentation
    Plasmoid.backgroundHints: PlasmaCore.Types.NoBackground
    toolTipMainText: i18n("Quick settings")

    Loader { id: netLoader; source: "backend/Network.qml" }
    Loader { id: btLoader; source: "backend/Bluetooth.qml" }
    Loader { id: soundLoader; source: "backend/Sound.qml" }
    Loader { id: screenLoader; source: "backend/Brightness.qml" }
    Loader { id: batteryLoader; source: "backend/Battery.qml" }
    Loader { id: quietLoader; source: "backend/Quiet.qml" }
    Loader { id: lookLoader; source: "backend/Look.qml" }
    Connections {
        target: lookLoader.item
        // Closed like the menu's other last buttons: the switch starts the bar again, and a notification that it did
        // not work would come up behind the menu.
        function onWanted(name) { root.expanded = false; commands.switchLook(name) }
    }
    Loader { id: capsLoader; source: "backend/CapsLock.qml" }
    Loader { id: layoutsLoader; source: "backend/Layouts.qml" }
    Loader { id: notesLoader; source: "backend/Notes.qml" }
    // Crest shows the number of unread notifications; a click there opens the list here, on the same screen.
    Loader { id: crestLoader; source: "backend/CrestNotes.qml" }
    Binding { target: crestLoader.item; when: !!crestLoader.item && !!notesLoader.item; property: "count"; value: notesLoader.item ? notesLoader.item.unread : -1 }
    Connections { target: crestLoader.item; function onWanted(output) { if (output === root.screenName) root.openPage("notifications") } }
    Loader { id: clipsLoader; source: "backend/Clipboard.qml" }
    Loader { id: drivesLoader; source: "backend/Drives.qml" }
    Loader { id: printingLoader; source: "backend/Printing.qml" }
    Loader { id: mediaLoader; source: "backend/Media.qml" }
    Loader { id: screenKeysLoader; source: "backend/ScreenKeyboard.qml" }
    // The hotspot is not offered until it has worked in the test VM. Then this is true. One that another program
    // turned on shows all the same; watching for its name on the bus does not start the service.
    readonly property bool hotspotOffered: false
    Loader { id: hotspotLoader; source: "backend/Hotspot.qml" }
    Binding { target: netLoader.item; when: !!netLoader.item; property: "sharing"; value: !!hotspotLoader.item && hotspotLoader.item.running }
    Connections {
        target: drivesLoader.item
        function onOpenFolder(path) { root.expanded = false; commands.openFolder(path) }
    }
    Commands { id: commands; clips: clipsLoader.item }

    property string phone: "unknown"       // on, off, unknown
    property bool byKeyboard: false        // the menu was opened with the keyboard
    property int barHeight: 0               // what the bar takes of its screen's height
    property int screenHeight: 768
    property string screenName: ""
    property string wantedPage: ""          // the page the menu goes to as soon as it is open
    function openPage(name) { root.byKeyboard = false; root.wantedPage = name; root.expanded = true }
    Plasmoid.onActivated: root.byKeyboard = true

    // Who is capturing (backend/CaptureList.qml).
    Loader { id: captureLoader; source: "backend/CaptureList.qml" }
    readonly property var captures: captureLoader.item ? captureLoader.item.captures : []
    // Without this the row names nothing (backend/Media.qml).
    Binding {
        target: mediaLoader.item; when: !!mediaLoader.item
        property: "hiddenWhy"; value: captureLoader.item ? captureLoader.item.titlesHidden : "off"
    }
    // The user's own time format, not a fixed 24 hours.
    function clock(d) { return d.toLocaleTimeString(Qt.locale(), Locale.ShortFormat) }

    function refreshPhone() {
        commands.readPhoneLink(function (code, out) { root.phone = out.trim() === "on" ? "on" : "off" })
    }
    onExpandedChanged: if (root.expanded) { refreshPhone(); if (netLoader.item) netLoader.item.look() }
    Component.onCompleted: refreshPhone()

    function act(what) {
        root.expanded = false
        if (what.indexOf("address:") === 0) {
            commands.openAddress(what.slice(8))
            return
        }
        if (what.indexOf("edit:") === 0) {
            commands.editConnection(what.slice(5))
            return
        }
        if (what.indexOf("send:") === 0) {
            commands.sendFile(what.slice(5))
            return
        }
        switch (what) {
        case "pair": commands.pairDevice(); break
        // Phone link is switched in Settings, which shows the warning and offers to mark this network as
        // home first. The tile only opens it, whether the link is on or off.
        case "phone": commands.openAddress("Devices/phone"); break
        case "settings": commands.openSettings(); break
        case "printers": commands.openPrinters(); break
        case "screenkeyboard": commands.showScreenKeyboard(); break
        case "permissions": commands.openPermissions(); break
        case "lock": commands.lock(); break
        case "leave": commands.leave(); break
        case "screens": commands.chooseScreens(); break
        }
    }

    compactRepresentation: Item {
        id: compact
        Layout.minimumWidth: button.implicitWidth
        Layout.preferredWidth: button.implicitWidth
        // Read here, in the bar's own window: the pop-up's window may still be on another screen.
        Binding { target: root; property: "screenHeight"; when: compact.Screen.height > 0; value: compact.Screen.height }
        Binding { target: root; property: "screenName"; value: compact.Screen.name }
        Binding {
            target: root; property: "barHeight"
            value: Plasmoid.formFactor === PlasmaCore.Types.Horizontal ? compact.Window.height : 0
        }

        // The user's accent. Read inside each window: outside one the theme has no highlight colour.
        Accent { id: barAccent }

        // The same colours as in the menu, so a low battery is one colour in both places. A light bar
        // text means a dark bar.
        Theme {
            id: barLook
            readonly property color text: compact.Kirigami.Theme.textColor
            dark: 0.2126 * text.r + 0.7152 * text.g + 0.0722 * text.b > 0.5
        }

        BarButton {
            id: button
            anchors.centerIn: parent
            // A 36px bar leaves a widget 22px: the button keeps 28 and stands past that, as far above as below.
            height: Math.max(28, Math.min(parent.height - 4, implicitHeight))
            ink: Kirigami.Theme.textColor
            warn: barLook.warn
            focusColor: barAccent.accent
            open: root.expanded
            net: netLoader.item
            sound: soundLoader.item
            battery: batteryLoader.item
            caps: !!capsLoader.item && capsLoader.item.on
            showPercent: Plasmoid.configuration.batteryPercent
            layoutCode: layoutsLoader.item ? layoutsLoader.item.code : ""
            label: i18n("Quick settings")
            onClicked: {
                root.byKeyboard = button.visualFocus
                root.expanded = !root.expanded
            }
        }
    }

    fullRepresentation: Item {
        id: popup

        // Plasma's pop-up frame has padding of its own; the menu paints over it so that its border and
        // background are its own in Light and Dark.
        KSvg.FrameSvgItem { id: plasmaFrame; visible: false; imagePath: "dialogs/background" }

        readonly property int menuWidth: menu.implicitWidth - plasmaFrame.margins.left - plasmaFrame.margins.right
        readonly property int menuHeight: menu.implicitHeight - plasmaFrame.margins.top - plasmaFrame.margins.bottom
        // The pop-up is exactly as large as the view in it.
        Layout.minimumWidth: menuWidth
        Layout.maximumWidth: menuWidth
        Layout.preferredWidth: menuWidth
        Layout.minimumHeight: menuHeight
        Layout.maximumHeight: menuHeight
        Layout.preferredHeight: menuHeight

        Kirigami.Theme.colorSet: Kirigami.Theme.Window
        Kirigami.Theme.inherit: false

        Accent { id: acc }

        Theme {
            id: look
            readonly property color ground: popup.Kirigami.Theme.backgroundColor
            dark: 0.2126 * ground.r + 0.7152 * ground.g + 0.0722 * ground.b < 0.5
            accent: acc.accent
            accentText: acc.accentText
        }

        Menu {
            id: menu
            x: -plasmaFrame.margins.left
            y: -plasmaFrame.margins.top
            t: look
            net: netLoader.item
            hotspot: hotspotLoader.item
            hotspotOffered: root.hotspotOffered
            bt: btLoader.item
            sound: soundLoader.item
            screen: screenLoader.item
            battery: batteryLoader.item
            quiet: quietLoader.item
            look: lookLoader.item
            notes: notesLoader.item
            clips: clipsLoader.item
            drives: drivesLoader.item
            printing: printingLoader.item
            media: mediaLoader.item
            keys: layoutsLoader.item
            screenKeys: screenKeysLoader.item
            phone: root.phone
            captures: root.captures
            clock: root.clock
            animate: Kirigami.Units.longDuration > 0
            maxHeight: M.tallest(root.screenHeight, root.barHeight)
            showPercent: Plasmoid.configuration.batteryPercent
            onPercentWanted: on => Plasmoid.configuration.batteryPercent = on
            onRequested: what => root.act(what)
        }

        // The pop-up's window becomes active some time after `expanded` changes, and Plasma then gives it
        // focus without a reason, which would hide the ring. So the menu waits for the window, then takes it.
        readonly property bool windowActive: Window.active
        Timer {
            id: takeFocus
            property int tries: 0
            interval: 50
            repeat: true
            onTriggered: {
                if (!popup.windowActive && ++tries < 40) return
                stop()
                menu.focusFirst(root.byKeyboard)
            }
        }
        function wantFocus() { takeFocus.tries = 0; takeFocus.restart() }
        // Unconditionally: at the first opening this is built before `expanded` can be seen to change.
        Component.onCompleted: { popup.wantFocus(); popup.toPage() }
        function toPage() {
            if (!root.expanded || root.wantedPage === "") return
            menu.load(root.wantedPage)
            root.wantedPage = ""
        }
        Connections {
            target: root
            function onWantedPageChanged() { popup.toPage() }
            function onExpandedChanged() {
                if (root.expanded) { popup.wantFocus(); popup.toPage(); return }
                takeFocus.stop()
                menu.reset()
                root.byKeyboard = false
            }
        }
    }
}
