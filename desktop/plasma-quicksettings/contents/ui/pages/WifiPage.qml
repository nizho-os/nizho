// Wi-Fi and cable: the network in use, your saved networks that are in range, and one row that opens all the
// others on a page of their own. Below them VPN and airplane mode. Without a Wi-Fi card the page is about the cable.
//
// `src` is backend/WifiList.qml, loaded with the page. Network names are only ever shown, never put into
// a command.
//
// SPDX-License-Identifier: GPL-3.0-or-later

import QtQuick
import "../MenuText.js" as M
import "../parts"

Page {
    id: page
    readonly property Item wifiPage: page   // for rows that have a `page` of their own
    property var net: null                  // backend/Network.qml
    property var src: loader.item
    property string openName                // the network that asks for its password
    property string openKind                // its card and kind of security, and its access point: another network
    property string openPoint               // with the same name must not get what was typed for this one
    property var changed: null              // { name, kind, point } of a field that closed by itself, until the next press
    property string typed                   // what was typed there so far
    property string openedName              // the connection in use whose details show
    property bool allFacts: false           // and all of them
    property string sureName                // the network that Forget asks about once more
    property bool sharing: false
    property bool others: false             // the page with all the networks that are not saved
    property bool shareWanted: false        // opened to show the code of the network in use: only right now
    property var hotspot: null              // backend/Hotspot.qml, or null while it is not offered
    // The card is busy with the hotspot: there is no Wi-Fi to join or leave.
    readonly property bool away: !!hotspot && hotspot.running
    property string at                      // the network the keyboard was last on

    readonly property bool cable: !!net && !net.hasWifi
    readonly property bool wifiOn: !!net && net.hasWifi && net.wifiOn && !away
    // Not on Wi-Fi and nothing saved in range: the strongest three show at once. They stay the same three while
    // the page with the others is open.
    readonly property bool nowhere: wifiOn && !!src && !src.onWifi && src.savedHere === 0
    property var strongest: []
    Binding on strongest { when: !page.others; value: page.nowhere ? page.src.others.slice(0, 3) : []; restoreMode: Binding.RestoreNone }

    title: sharing ? i18n("Share this Wi-Fi") : others ? i18n("Other networks") : cable ? i18n("Cable") : i18n("Wi-Fi")
    settingsLabel: others ? i18n("Hidden network") : i18n("Wi-Fi settings")
    footIcon: others ? "plus" : "sliders-horizontal"
    footOut: others
    rowHeight: others ? 40 : 0
    address: others ? "Wi-Fi/hidden" : "Wi-Fi"

    // The control that opened a page, for the keyboard to come back to.
    function opener(name) { return hotspotRow.button }
    function shareNow() {
        var button = shareWanted && !sharing ? find(page, "share") : null
        if (!button) return
        shareWanted = false
        button.clicked()
    }
    Component.onCompleted: shareNow()
    // The code holds the password: it must not appear by itself when a network connects later.
    Timer { interval: 2000; running: page.shareWanted; onTriggered: page.shareWanted = false }
    PointHandler { parent: page; onActiveChanged: if (active) page.shareWanted = false }
    // A name as it is shown: also one with nothing in it that can be, and one that looks like another.
    function called(name) {
        if (name === "") return ""
        var nth = src ? src.nth(name) : 1
        return (M.plain(name) || i18n("Unnamed network")) + (nth > 1 ? " (" + nth + ")" : "")
    }
    function ask(name, model) {
        shareWanted = false
        typed = ""
        changed = null
        openName = ""
        openKind = model ? src.kind(model) : ""
        openPoint = model ? src.point(model) : ""
        openName = name
        Qt.callLater(keepFocus)
    }
    Connections {
        target: page.src
        function onMoved(name, from, to) { if (name === page.openName && from === page.openPoint) page.openPoint = to }
        // The network is gone, or it is another one now: what was typed goes with it.
        function onListed() {
            if (page.changed && page.src.has(page.changed.name, page.changed.kind, page.changed.point)) page.changed = null      // the same one is back
            if (page.openName === "" || page.src.has(page.openName, page.openKind, page.openPoint)) return
            var was = { name: page.openName, kind: page.openKind, point: page.openPoint }
            page.ask("")
            page.changed = was
        }
    }
    function closeOthers() { others = false; ask(""); toTop() }
    function openOthers() { others = true; toTop(); ask("") }
    onWifiOnChanged: if (!wifiOn) closeOthers()
    // Back inside the page first; false when there is nothing of its own to go back from.
    function stepBack() {
        shareWanted = false
        if (!sharing && !others) return false
        var from = sharing ? "share" : "others", ring = keys
        if (sharing) { sharing = false; src.stopSharing() } else closeOthers()
        focusOn(find(page, from), ring)
        return true
    }

    // --- the keyboard ---
    // Rows come and go with the networks. The keyboard stays on the network it was on, or goes to Back.
    property bool keys: false               // the ring shows: someone uses the keyboard
    function inside(item) { for (var up = item; up; up = up.parent) if (up === page) return true; return false }
    // A closed field or the empty place of a row can still have the focus: only a control that shows counts.
    function holds(item) { return !!item && item.visible && (item.visualFocus !== undefined || item.echoMode !== undefined) && inside(item) }
    function find(item, name, network) {
        for (var i = 0; i < item.children.length; i++) {
            var c = item.children[i]
            if (!c.visible) continue
            if (c.objectName === name && (network === undefined || c.name === network)) return c
            var deeper = find(c, name, network)
            if (deeper) return deeper
        }
        return null
    }
    function focusOn(item, ring) { (item || backButton).forceActiveFocus(ring ? Qt.TabFocusReason : Qt.OtherFocusReason) }
    function keepFocus() {
        var window = page.Window.window
        if (!window || !window.active || !page.visible || !page.enabled || holds(window.activeFocusItem)) return
        focusOn(at === "" ? null : find(page, "network", at), keys)
    }
    Connections {
        target: page.Window.window
        ignoreUnknownSignals: true
        function onActiveFocusItemChanged() {
            var item = page.Window.window.activeFocusItem
            if (!page.holds(item)) { Qt.callLater(page.keepFocus); return }
            if (item.visualFocus !== undefined) page.keys = item.visualFocus
            if (item.objectName !== "network" && item.objectName !== "password") page.at = ""
        }
    }
    function move(forward) {
        shareWanted = false
        var from = page.Window.window.activeFocusItem, to = from ? from.nextItemInFocusChain(forward) : null
        if (to && inside(to)) to.forceActiveFocus(forward ? Qt.TabFocusReason : Qt.BacktabFocusReason)
    }
    Keys.onDownPressed: move(true)
    Keys.onUpPressed: move(false)

    Loader { id: loader; source: "../backend/WifiList.qml" }
    // Look for networks while the page shows, and only then.
    Timer {
        running: page.visible && page.wifiOn && !!page.src
        interval: 15000
        repeat: true
        triggeredOnStart: true
        onTriggered: page.src.scan()
    }

    tail: MenuSwitch {
        objectName: "wifiSwitch"
        t: page.t
        visible: !page.sharing && !page.others && !!page.net && page.net.hasWifi
        enabled: !!page.net && page.net.canSwitch && !page.away
        waiting: page.away
        on: page.wifiOn
        label: i18n("Wi-Fi")
        onClicked: page.net.setWifi(!page.net.wifiOn)
    }

    // One of these for each network; only the rows that belong in this part of the page are made.
    component Rows: Repeater {
        id: rows
        required property var wanted        // function (model) -> true or false
        required property Component row
        property int across: 408
        model: page.src ? page.src.networks : null
        delegate: Loader {
            required property var model
            active: !!model && rows.wanted(model)
            visible: active
            width: rows.across
            sourceComponent: rows.row
        }
    }
    component Gap: Item {                   // a line with room above and below it
        property int over: 7
        property int under: 7
        width: 408
        height: over + 1 + under
        Line { t: page.t; y: parent.over; width: 408 }
    }
    component Say: Label { px: 12; wrapMode: Text.Wrap; color: page.t.lo }

    // --- in use: these stay in place ---
    above: [
        Rows {
            wanted: function (model) { return !page.sharing && !page.others && page.src.place(model) === "current" && !(page.away && page.src.isWifi(model)) }
            row: Component {
                ListRow {
                    id: current
                    readonly property var model: parent ? parent.model : null
                    readonly property bool wifi: page.src.isWifi(model)
                    readonly property string name: page.src.name(model)
                    readonly property bool opened: page.openedName === name
                    readonly property var speed: page.src.speed(model)
                    objectName: "current"
                    t: page.t
                    line: false
                    iconName: wifi ? M.wifiBars(page.src.strength(model)) : "network"
                    title: page.called(name)
                    detail: speed.active && !opened ? i18n("In use now: %1 down, %2 up", M.rate(speed.down), M.rate(speed.up)) : i18n("Connected")
                    Component.onCompleted: Qt.callLater(page.shareNow)
                    // The arrow stands in line with the others on the page; what can be pressed reaches past it.
                    Item {
                        width: (share.visible ? share.width + 2 : 0) + 28
                        height: 40
                        Button {
                            id: share
                            objectName: "share"
                            t: page.t
                            visible: current.wifi && !page.src.needsMore(current.model)
                            iconName: "qr-code"
                            text: i18n("Share")
                            onClicked: { page.sharing = true; page.src.share(current.model) }
                        }
                        Press {
                            objectName: "expand"
                            x: parent.width - 28
                            width: 40
                            height: 40
                            label: current.opened ? i18n("Hide the details") : i18n("Show the details")
                            onClicked: { page.toTop(); page.sureName = ""; page.allFacts = false; page.openedName = current.opened ? "" : current.name }
                            Icon { anchors.centerIn: parent; name: current.opened ? "caret-up" : "caret-down"; size: 16; color: page.t.lo }
                            FocusRing { t: page.t; visible: parent.visualFocus }
                        }
                    }
                }
            }
        },
        Rows {
            wanted: function (model) { return !page.sharing && !page.others && page.src.place(model) === "connecting" && !page.away }
            row: Component {
                ListRow {
                    objectName: "connecting"
                    t: page.t
                    line: false
                    iconName: M.wifiBars(page.src.strength(parent ? parent.model : null))
                    title: page.called(page.src.name(parent ? parent.model : null))
                    detail: i18n("Connecting")
                }
            }
        },
        // A network from the other page that could not be joined shows here, or nobody would see it.
        Rows {
            wanted: function (model) {
                return !page.sharing && !page.others && !page.away && page.src.failed !== "" && page.src.failed === page.src.name(model)
                    && page.src.place(model) === "other" && page.strongest.indexOf(page.src.name(model)) < 0
            }
            row: Component { WifiRow { page: wifiPage; model: parent ? parent.model : null } }
        },
        ListRow {
            t: page.t
            visible: !page.sharing && page.cable
            line: false
            iconName: "wifi-x"
            title: i18n("No Wi-Fi card found")
            detail: i18n("Without one there are no networks to join.")
        },
        Item {
            visible: !page.sharing && !!page.net && page.net.hasWifi && !page.net.wifiOn
            width: 408
            height: Math.max(40, off.height + 20)
            Icon { x: 2; anchors.verticalCenter: parent.verticalCenter; name: "wifi-slash"; size: 20; color: page.t.hi }
            Label {
                id: off
                x: 36
                width: 372
                anchors.verticalCenter: parent.verticalCenter
                wrapMode: Text.Wrap
                color: page.t.lo
                text: page.net && !page.net.canSwitch ? i18n("Wi-Fi is off by a switch or key on this computer.") : i18n("Wi-Fi is off. Turn it on to see networks.")
            }
        }
    ]

    // --- the code to scan ---
    Column {
        visible: page.sharing
        width: 408
        spacing: 8
        Label { width: parent.width; visible: !page.src || page.src.code === ""; height: 40; text: i18n("Waiting for the password"); px: 12; color: page.t.lo }
        Rectangle {
            visible: !!page.src && page.src.code !== ""
            anchors.horizontalCenter: parent.horizontalCenter
            width: 260
            height: 260
            radius: 8
            color: "#ffffff"
            Loader {
                anchors { fill: parent; margins: 16 }
                active: page.sharing && !!page.src && page.src.code !== ""
                source: "../backend/QrCode.qml"
                onLoaded: item.code = Qt.binding(function () { return page.src.code })
            }
        }
        Label { width: parent.width; text: i18n("Scan with the phone's camera. Anyone who scans this code can join this Wi-Fi."); px: 12; lineHeight: 18; wrapMode: Text.Wrap; color: page.t.lo; bottomPadding: 12 }
    }

    // --- the details of the connection whose arrow is open ---
    Rows {
        wanted: function (model) { return !page.sharing && !page.others && page.src.place(model) === "current" && !(page.away && page.src.isWifi(model)) && page.openedName === page.src.name(model) }
        row: Component {
            Column {
                id: details
                readonly property var model: parent ? parent.model : null
                readonly property bool wifi: page.src.isWifi(model)
                readonly property string name: page.src.name(model)
                readonly property var speed: page.src.speed(model)
                component Fact: Item {
                    property string name
                    property string value
                    visible: name !== "" && value !== ""
                    x: 36
                    width: 372
                    height: 24
                    Accessible.role: Accessible.StaticText
                    Accessible.name: name + ": " + value
                    Label { id: what; text: parent.name; px: 12; height: 24; color: page.t.lo }
                    Label { x: what.width + 12; width: parent.width - x; horizontalAlignment: Text.AlignRight; text: parent.value; px: 12; font.features: ({ "tnum": 1 }); height: 24; color: page.t.hi }
                }
                component Facts: Repeater {
                    id: facts
                    required property string place
                    model: page.src.facts(details.model)
                    delegate: Fact {
                        required property var model
                        readonly property bool here: page.src.factPlace(details.model, model) === facts.place
                        name: here ? page.src.factName(model) : ""
                        value: page.src.factValue(model)
                    }
                }
                Heading { t: page.t; first: true; visible: page.src.connections > 1; text: page.called(details.name) }
                Fact {
                    objectName: "inUse"
                    name: i18n("In use now")
                    // Kept free for the few seconds until the first reading.
                    visible: true
                    value: !details.speed.known ? "" : details.speed.active ? i18n("%1 down, %2 up", M.rate(details.speed.down), M.rate(details.speed.up)) : details.speed.heard ? i18n("Less than 10 KB/s") : i18n("No reading")
                }
                Loader {
                    id: link
                    readonly property int mbit: item ? item.mbit : 0
                    active: details.wifi
                    source: "../backend/WifiLink.qml"
                    onLoaded: item.card = Qt.binding(function () { return page.src.card(details.model) })
                }
                Fact { objectName: "link"; name: i18n("Wi-Fi link"); value: link.mbit > 0 ? i18n("%1 Mbit/s", link.mbit) : "" }
                Say { visible: link.mbit > 0; x: 36; width: 372; topPadding: 2; bottomPadding: 10; text: i18n("This is the link to the router, not your internet speed.") }
                Fact {
                    name: details.wifi ? i18n("Signal") : ""
                    value: page.src.strength(details.model) > 66 ? i18n("Strong") : page.src.strength(details.model) > 33 ? i18n("Fair") : i18n("Weak")
                }
                Facts { place: "first" }
                Facts { place: page.allFacts ? "more" : "none" }
                Press {
                    id: moreFacts
                    objectName: "moreFacts"
                    x: 36
                    width: 372
                    height: 24
                    label: page.allFacts ? i18n("Fewer details") : i18n("More details")
                    onClicked: page.allFacts = !page.allFacts
                    Label { text: moreFacts.label; px: 12; height: 24; color: page.t.lo }
                    Icon { anchors { right: parent.right; verticalCenter: parent.verticalCenter } name: page.allFacts ? "caret-up" : "caret-down"; size: 16; color: page.t.lo }
                    FocusRing { t: page.t; anchors { leftMargin: -6; rightMargin: -6 } visible: moreFacts.visualFocus }
                }
                Item {
                    width: 408
                    height: 42
                    Row {
                        x: 36
                        y: 3
                        spacing: 8
                        Button { objectName: "disconnect"; t: page.t; text: i18n("Disconnect"); onClicked: page.src.disconnect(details.model) }
                        Button {
                            objectName: "forget"
                            readonly property bool sure: page.sureName === details.name
                            t: page.t
                            text: sure ? i18n("Forget this network?") : i18n("Forget")
                            // The question takes the button's place: a double click must not answer it.
                            Timer { id: read; interval: 500 }
                            onSureChanged: if (sure) read.restart()
                            onClicked: if (!sure) page.sureName = details.name; else if (!read.running) { page.sureName = ""; page.src.forget(details.model) }
                        }
                        Button { objectName: "edit"; t: page.t; text: i18n("Edit"); onClicked: page.requested("edit:" + page.src.uuid(details.model)) }
                    }
                }
            }
        }
    }

    // --- networks to join ---
    Heading { objectName: "savedHeading"; t: page.t; first: page.aboveHeight === 0; visible: !page.sharing && !page.others && page.wifiOn && page.src.savedHere > 0; text: i18n("Saved") }
    Rows {
        wanted: function (model) { return !page.sharing && !page.others && page.wifiOn && page.src.place(model) === "saved" }
        row: Component { WifiRow { page: wifiPage; model: parent ? parent.model : null } }
    }
    Heading { t: page.t; first: page.aboveHeight === 0; visible: !page.sharing && !page.others && page.strongest.length > 0; text: i18n("Nearby") }
    Rows {
        wanted: function (model) {
            return !page.sharing && page.wifiOn && page.src.place(model) === "other" && (page.strongest.indexOf(page.src.name(model)) >= 0) !== page.others
        }
        row: Component { WifiRow { page: wifiPage; model: parent ? parent.model : null } }
    }

    // --- these stay in place too ---
    // Closer together when the page is cut to the screen, so that more of the list shows.
    readonly property bool tight: 105 + aboveHeight + listHeight + (wifiOn ? 71 : 16) + more.height + 7 > maxHeight
    below: [
        Gap { visible: !page.sharing && !page.others && page.wifiOn && !page.nowhere; over: page.tight ? 3 : 7; under: over },
        ShortRow {
            objectName: "others"
            t: page.t
            visible: !page.sharing && !page.others && page.wifiOn
            iconName: "dots-three"
            title: i18n("Other networks")
            value: page.src ? page.src.others.length - page.strongest.length : ""
            arrow: true
            onClicked: { var ring = visualFocus; page.openOthers(); page.focusOn(null, ring) }
        },
        Gap { visible: !page.sharing && !page.others && page.aboveHeight + page.listHeight > 0; over: page.tight ? 3 : 7; under: 8 },
        HotspotRow { id: hotspotRow; visible: !!hotspot && !page.sharing && !page.others; hotspot: page.cable ? null : page.hotspot; t: page.t; onOpened: page.requested("hotspot") },
        Column {
            id: more
            visible: !page.sharing && !page.others
            width: 408
            Rows {
                across: 409                 // the switch is drawn 1 px inside what can be pressed
                wanted: function (model) { return page.src.isVpn(model) }
                row: Component {
                    ListRow {
                        id: vpn
                        readonly property var model: parent ? parent.model : null
                        objectName: "vpn"
                        t: page.t
                        line: false
                        iconName: "globe-simple"
                        title: page.called(page.src.name(model))
                        detail: page.src.busy(model) ? i18n("Connecting") : ""
                        MenuSwitch {
                            t: page.t
                            on: page.src.inUse(vpn.model)
                            label: vpn.title
                            onClicked: if (on) page.src.disconnect(vpn.model); else page.src.activate(vpn.model)
                        }
                    }
                }
            }
            ListRow {
                objectName: "airplane"
                t: page.t
                width: 409
                line: false
                iconName: "airplane-tilt"
                title: i18n("Airplane mode")
                MenuSwitch {
                    t: page.t
                    on: !!page.src && page.src.airplane
                    label: i18n("Airplane mode")
                    onClicked: page.src.setAirplane(!page.src.airplane)
                }
            }
        },
        Item { visible: !page.sharing; width: 408; height: 7 }
    ]
}
