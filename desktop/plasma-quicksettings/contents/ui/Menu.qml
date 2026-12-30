// What the pop-up holds: the first view and, beside it, the page that was opened. A page slides in from the
// right and back out in 167 ms (not at all when animations are off); only the open page is loaded.
//
// SPDX-License-Identifier: GPL-3.0-or-later

import QtQuick
import "parts"

Item {
    id: menu

    required property Theme t
    property var net: null
    property var bt: null
    property var sound: null
    property var screen: null
    property var battery: null
    property var quiet: null
    property var look: null
    property var notes: null
    property var clips: null
    property var drives: null
    property var printing: null
    property var media: null
    property var keys: null
    property var screenKeys: null
    property string phone: "unknown"
    property var captures: []
    property var clock: null
    property var hotspot: null              // backend/Hotspot.qml
    property bool hotspotOffered: true      // whether it can be turned on from here (main.qml)
    // One that is on always shows, whoever turned it on, and can be turned off here.
    readonly property var hotspotShown: hotspot && (hotspotOffered || hotspot.present) ? hotspot : null
    onHotspotShownChanged: {
        if (hotspotShown || !holder.item) return
        // It is off and not offered: its pages go, and the row goes, perhaps with the keyboard in it.
        if (parents[page]) load("wifi")
        else if (page === "wifi") {
            var way = holder.item.opener("hotspot")
            if (way && way.activeFocus) holder.item.backButton.forceActiveFocus(way.visualFocus ? Qt.TabFocusReason : Qt.MouseFocusReason)
        }
    }
    property bool animate: true
    property bool showPercent: false

    signal percentWanted(bool on)
    property real maxHeight: 10000

    property string page: ""                // "" is the first view
    property bool keyboard: false
    property string shown: ""               // the page that is loaded, until it has slid out
    readonly property Item homeItem: home
    readonly property Item pageItem: holder.item

    // Anything that needs a program or closes the menu (main.qml acts).
    signal requested(string what)

    readonly property var pages: ({ wifi: "pages/WifiPage.qml", bluetooth: "pages/BluetoothPage.qml",
                                    sound: "pages/SoundPage.qml",
                                    battery: "pages/BatteryPage.qml",
                                    display: "pages/DisplayPage.qml", notifications: "pages/NotificationsPage.qml",
                                    clipboard: "pages/ClipboardPage.qml",
                                    hotspot: "pages/HotspotPage.qml", hotspotdevices: "pages/HotspotDevicesPage.qml" })
    // Where Back goes from a page that another page opened.
    readonly property var parents: ({ hotspot: "wifi", hotspotdevices: "hotspot" })

    implicitWidth: 440
    implicitHeight: page !== "" && holder.item ? holder.item.implicitHeight : home.implicitHeight
    width: implicitWidth
    height: implicitHeight
    clip: true

    function open(name, extra) {
        // The focus ring shows only to someone who came here with the keyboard.
        var from = page === "" ? home.opener(name) : holder.item && holder.item.opener ? holder.item.opener(name) : null
        keyboard = !!from && from.visualFocus === true
        load(name, extra)
    }
    function load(name, extra) {
        var given = { t: menu.t }
        if (parents[name] || name === "wifi") given.hotspot = menu.hotspotShown
        shown = name
        holder.setSource(pages[name], Object.assign(given, extra))
        page = name
        if (holder.item) holder.item.backButton.forceActiveFocus(keyboard ? Qt.TabFocusReason : Qt.MouseFocusReason)
    }
    // On opening. The focus ring shows only to someone who opened the menu with the keyboard.
    function focusFirst(byKeyboard) {
        if (page !== "") return
        keyboard = byKeyboard
        // A control that still had focus from last time would keep its old ring.
        menu.forceActiveFocus()
        home.firstControl().forceActiveFocus(byKeyboard ? Qt.TabFocusReason : Qt.MouseFocusReason)
    }
    // Back to the first view, with the keyboard on what opened the page. A page that shows something of its own
    // over its first view goes back to that first.
    function back() {
        if (page !== "" && holder.item && holder.item.stepBack && holder.item.stepBack()) return
        var from = page
        if (parents[from]) {
            // The page it came from takes this one's place, with the keyboard on what had opened it.
            load(parents[from])
            var way = holder.item ? holder.item.opener(from) : null
            if (way && way.visible) way.forceActiveFocus(keyboard ? Qt.TabFocusReason : Qt.MouseFocusReason)
            return
        }
        page = ""
        var item = home.opener(from)
        if (item) item.forceActiveFocus(keyboard ? Qt.TabFocusReason : Qt.MouseFocusReason)
    }
    function reset() {
        page = ""
        shown = ""
        holder.source = ""
        home.capturesOpen = false
    }

    Keys.onEscapePressed: event => { if (menu.page !== "") menu.back(); else event.accepted = false }

    MenuFrame { anchors.fill: parent; t: menu.t }

    Home {
        id: home
        x: menu.page === "" ? 0 : -menu.width
        visible: x > -menu.width
        enabled: menu.page === ""
        t: menu.t
        net: menu.net
        bt: menu.bt
        sound: menu.sound
        screen: menu.screen
        battery: menu.battery
        quiet: menu.quiet
        look: menu.look
        notes: menu.notes && menu.notes.unread > 0 ? i18n("%1 new", menu.notes.unread) : ""
        phone: menu.phone
        drives: menu.drives
        printing: menu.printing
        media: menu.media
        keys: menu.keys
        screenKeys: menu.screenKeys
        maxHeight: menu.maxHeight
        captures: menu.captures
        clock: menu.clock
        onRequested: what => {
            // The cable tile opens the same page as Wi-Fi.
            var name = what === "internet" ? "wifi" : what
            if (menu.pages[name] !== undefined) menu.open(name)
            else menu.requested(what)
        }
        Behavior on x { enabled: menu.animate; NumberAnimation { duration: 167; easing.type: Easing.BezierSpline; easing.bezierCurve: [0, 0, 0, 1, 1, 1] } }
    }

    Loader {
        id: holder
        x: menu.page === "" ? menu.width : 0
        visible: x < menu.width
        enabled: menu.page !== ""
        // A function cannot go through a Binding, so the clock is handed over once.
        onLoaded: if (item.hasOwnProperty("clock")) item.clock = menu.clock
        onXChanged: if (menu.page === "" && x >= menu.width && source != "") { source = ""; menu.shown = "" }
        Behavior on x { enabled: menu.animate; NumberAnimation { duration: 167; easing.type: Easing.BezierSpline; easing.bezierCurve: [0, 0, 0, 1, 1, 1] } }
    }
    // What each page is given; a page takes only what it declares.
    Binding { target: holder.item; when: !!holder.item; property: "maxHeight"; value: menu.maxHeight }
    Binding { target: holder.item; when: !!holder.item && holder.item.hasOwnProperty("net"); property: "net"; value: menu.net }
    Binding { target: holder.item; when: !!holder.item && holder.item.hasOwnProperty("bt"); property: "bt"; value: menu.bt }
    Binding { target: holder.item; when: !!holder.item && holder.item.hasOwnProperty("sound"); property: "sound"; value: menu.sound }
    Binding { target: holder.item; when: !!holder.item && holder.item.hasOwnProperty("screen"); property: "screen"; value: menu.screen }
    Binding { target: holder.item; when: !!holder.item && holder.item.hasOwnProperty("battery"); property: "battery"; value: menu.battery }
    Binding { target: holder.item; when: !!holder.item && holder.item.hasOwnProperty("showPercent"); property: "showPercent"; value: menu.showPercent }
    Binding { target: holder.item; when: !!holder.item && holder.item.hasOwnProperty("notes"); property: "notes"; value: menu.notes }
    Binding { target: holder.item; when: !!holder.item && holder.item.hasOwnProperty("clips"); property: "clips"; value: menu.clips }
    Binding { target: holder.item; when: !!holder.item && holder.item.hasOwnProperty("quiet"); property: "quiet"; value: menu.quiet }
    Binding { target: holder.item; when: !!holder.item && menu.page === "wifi"; property: "hotspot"; value: menu.hotspotShown; restoreMode: Binding.RestoreNone }
    Connections {
        target: holder.item
        ignoreUnknownSignals: true
        function onPercentWanted(on) { menu.percentWanted(on) }
        function onBack() { menu.back() }
        function onRequested(what) {
            if (what === "share") menu.load("wifi", { shareWanted: true })
            else if (menu.pages[what] !== undefined) menu.open(what)
            else menu.requested(what)
        }
    }
}
