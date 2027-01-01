// The list of networks for the Wi-Fi page, and what can be done with one: the same calls KDE's own network
// popup makes. Loaded only while the page shows; scans and speed readings stop with it.
//
// plasma-api: org.kde.plasma.networkmanagement AppletProxyModel sourceModel
// plasma-api: org.kde.plasma.networkmanagement NetworkModel setDeviceStatisticsRefreshRateMs
// plasma-api: org.kde.plasma.networkmanagement Handler requestScan activateConnection addAndActivateConnection deactivateConnection removeConnection requestWifiCode wifiCodeReceived connectionActivationFailed enableAirplaneMode
// plasma-api: org.kde.plasma.networkmanagement Configuration airplaneModeEnabled
// plasma-api: org.kde.plasma.networkmanagement Enums Activating Activated Vpn Wired Wireless UnknownSecurity NoneSecurity OWE StaticWep WpaPsk Wpa2Psk SAE WpaEap Wpa2Eap Wpa3SuiteB192 DynamicWep Leap
// plasma-api: org.kde.plasma.networkmanagement NetworkModelItem UnavailableConnection
// plasma-api-roles: org.kde.plasma.networkmanagement NetworkModel ItemUniqueName Ssid Type ItemType ConnectionState SecurityType Signal ConnectionPath DevicePath SpecificPath Uuid RxBytes TxBytes ConnectionDetailsModel
// plasma-api-roles: org.kde.plasma.networkmanagement ConnectionDetailsModel detailLabel detailValue
//
// SPDX-License-Identifier: GPL-3.0-or-later

import QtQuick
import QtQml.Models
import org.kde.plasma.networkmanagement as PlasmaNM
import "Speed.js" as Speed
import "../MenuText.js" as M

QtObject {
    id: wifi

    property string code                    // the text of the code to share, once asked for
    property var sharing: null              // the Ssid it was asked for, or null
    property string failed                  // name of the network that last could not be joined
    property string joining                 // name of the network last asked for from here
    property string waiting                 // the same, until NetworkManager starts on it (or 20 s have passed)
    property Timer patience: Timer { interval: 20000; running: wifi.waiting !== ""; onTriggered: wifi.waiting = "" }
    readonly property bool airplane: PlasmaNM.Configuration.airplaneModeEnabled

    // Sorted as KDE's popup sorts: in use first, then saved, then by signal.
    property QtObject networks: PlasmaNM.AppletProxyModel { sourceModel: wifi.source }
    property QtObject source: PlasmaNM.NetworkModel {}
    property QtObject handler: PlasmaNM.Handler {
        // It holds the password: only for the network whose code still shows, not one that comes after Back.
        onWifiCodeReceived: (data, ssid) => { if (wifi.sharing !== null && ssid === wifi.sharing) wifi.code = data }
        onConnectionActivationFailed: (connectionPath, message) => { wifi.failed = wifi.joining; wifi.joining = ""; wifi.waiting = "" }
    }

    // --- what one row is ---
    // A network that goes takes its values with it a moment before its row on the page: then it is `none`.
    readonly property var none: ({ ItemUniqueName: "", Type: -1, ItemType: -1, ConnectionState: 0, SecurityType: 0, Signal: 0,
                                   ConnectionPath: "", DevicePath: "", SpecificPath: "", Uuid: "", ConnectionDetailsModel: null })
    function name(model) { return (model || none).ItemUniqueName }
    function strength(model) { return (model || none).Signal }
    function uuid(model) { return (model || none).Uuid || "" }
    function card(model) { return (model || none).DevicePath }
    // Which one it is, beside its name: a name can be taken by anyone. The access point is kept apart, because
    // KDE moves a network from one of its own to a stronger one while it stays in the list.
    function kind(model) { return (model || none).DevicePath + " " + (model || none).SecurityType }
    function point(model) { return (model || none).SpecificPath }
    // What goes through this connection's card: { known, heard, active, down, up }, the last two in bytes a second.
    function speed(model) { return speeds[(model || none).DevicePath] || { known: false, heard: false, active: false, down: 0, up: 0 } }
    // What KDE's own popup lists for the connection in use, in its words.
    function facts(model) { return (model || none).ConnectionDetailsModel }
    function factName(fact) {
        // KDE writes its labels With Capitals; only the English ones are changed.
        return (fact.detailLabel || "").replace(/ (Address|Type|Speed|Default|Gateway|Primary|Secondary|Nameserver)\b/g, function (word) { return word.toLowerCase() })
            .replace(" primary nameserver", " nameserver")
    }
    function factValue(fact) { return fact.detailValue || "" }
    // Where a fact goes: "first" is always there, "more" on request, "" nowhere, because the page says it itself:
    // the network's name, its signal and the speed of the link.
    function factPlace(model, fact) {
        var label = fact.detailLabel || ""
        if (label === "" || factValue(fact) === "") return ""
        if (label === kde("IPv4 Address")) return "first"
        if (isWifi(model) && [kde("Access Point (SSID)"), kde("Signal Strength"), kde("Connection Speed")].indexOf(label) >= 0) return ""
        return "more"
    }
    // KDE's own words, as it shows them in the language in use.
    function kde(text) { return typeof i18nd === "function" ? i18nd("plasmanetworkmanagement-libs", text) : text }
    function isWifi(model) { return (model || none).Type === PlasmaNM.Enums.Wireless && (model || none).ItemType !== PlasmaNM.NetworkModelItem.UnavailableConnection }
    function isWired(model) { return (model || none).Type === PlasmaNM.Enums.Wired }
    function isVpn(model) { return (model || none).Type === PlasmaNM.Enums.Vpn }
    function inUse(model) { return (model || none).ConnectionState === PlasmaNM.Enums.Activated }
    function busy(model) { return (model || none).ConnectionState === PlasmaNM.Enums.Activating }
    function saved(model) { return (model || none).ConnectionPath !== "" }
    function open(model) { return (model || none).SecurityType === PlasmaNM.Enums.NoneSecurity || (model || none).SecurityType === PlasmaNM.Enums.OWE }
    // KDE cannot say; backend/WifiFlags.qml asks the access point.
    function unsure(model) { return isWifi(model) && !saved(model) && (model || none).SecurityType === PlasmaNM.Enums.UnknownSecurity }
    // Has one password for everyone, that can be typed in the menu. As in KDE's own popup every other kind is just
    // joined: KDE calls a new network without a password "unknown" (see unsure).
    function asks(model) { return [PlasmaNM.Enums.StaticWep, PlasmaNM.Enums.WpaPsk, PlasmaNM.Enums.Wpa2Psk, PlasmaNM.Enums.SAE].indexOf((model || none).SecurityType) >= 0 }
    function connecting(model) { return isWifi(model) && !inUse(model) && (busy(model) || waiting !== "" && waiting === name(model)) }
    // Which part of the page a row belongs to: "current", "connecting", "saved", "other", or "" for none.
    function place(model) {
        if (!isWifi(model)) return isWired(model) && inUse(model) ? "current" : ""
        return inUse(model) ? "current" : connecting(model) ? "connecting" : saved(model) ? "saved" : "other"
    }
    // Networks that need more than a password are set up in the full window.
    function needsMore(model) {
        var s = (model || none).SecurityType, E = PlasmaNM.Enums
        return s === E.WpaEap || s === E.Wpa2Eap || s === E.Wpa3SuiteB192 || s === E.DynamicWep || s === E.Leap
    }

    // --- what can be done ---
    function scan() { handler.requestScan() }
    function activate(model) {
        failed = ""
        joining = model.ItemUniqueName
        if (isWifi(model)) waiting = joining
        handler.activateConnection(model.ConnectionPath, model.DevicePath, model.SpecificPath)
    }
    function join(model, password) {
        failed = ""
        joining = model.ItemUniqueName
        if (isWifi(model)) waiting = joining
        if (password === "") handler.addAndActivateConnection(model.DevicePath, model.SpecificPath)
        else handler.addAndActivateConnection(model.DevicePath, model.SpecificPath, password)
    }
    function disconnect(model) { handler.deactivateConnection(model.ConnectionPath, model.DevicePath) }
    function forget(model) { handler.removeConnection(model.ConnectionPath) }
    function share(model) {
        code = ""
        sharing = model.Ssid
        handler.requestWifiCode(model.ConnectionPath, model.Ssid, model.SecurityType)
    }
    function stopSharing() { sharing = null; code = "" }
    function setAirplane(on) {
        handler.enableAirplaneMode(on)
        PlasmaNM.Configuration.airplaneModeEnabled = on
    }

    // --- how much goes through a card ---
    // The one place that sets a card's refresh rate: on for the cards in use while the page is loaded, off when
    // nobody needs them any more. The rows never set it: an old row can go after its new one has come, and a row
    // can get its card a moment after it is in use.
    property int pace: 2000                 // ms between two readings
    property bool onWifi: false             // a Wi-Fi network is in use, or being joined
    property int connections: 0             // how many are in use, a cable too
    property int savedHere: 0               // saved networks in range that are not in use
    signal listed()                         // the list has settled after a change
    signal moved(string name, string from, string to)       // the same row has another access point now
    function has(name, kind, point) {
        for (var i = 0; i < rows.count; i++) {
            var row = rows.objectAt(i)
            if (row && row.name === name && row.kind === kind && row.point === point && row.place === "other") return true
        }
        return false
    }
    property var others: []                 // names of the networks that are not saved, the strongest first
    property bool closing: false            // a late call must not reach into a page that goes
    function sort() {
        if (closing) return
        var wireless = false, used = 0, known = 0, found = []
        for (var i = 0; i < rows.count; i++) {
            var row = rows.objectAt(i)
            if (!row) continue
            if (row.place === "current") used++
            if (row.place === "saved") known++
            if (row.place === "other") found.push(row)
            if (row.place === "connecting" || row.place === "current" && row.wireless) wireless = true
            if (waiting !== "" && row.name === waiting && (row.place === "current" || row.started)) Qt.callLater(function () { wifi.waiting = "" })
        }
        tellApart()
        found.sort(function (a, b) { return b.signalStrength - a.signalStrength })
        var names = found.map(function (row) { return row.name })
        if (names.join("\n") !== others.join("\n")) others = names
        onWifi = wireless
        connections = used
        savedHere = known
        listed()
    }

    // Names that are drawn alike though they differ: yours stays as it is, the next ones get a number. The number stays
    // while the page is loaded, also when the others go. The keys begin with "=": a name can be "constructor".
    property var alike: ({})                // what is drawn -> [{ name, yours }], in the order they came
    property var numbers: ({})              // a real name -> its number, from 2 on
    function nth(name) { return numbers["=" + name] || 1 }
    function tellApart() {
        for (var i = 0; i < rows.count; i++) {
            var row = rows.objectAt(i)
            if (!row || !row.wireless || row.name === "") continue
            var drawn = "=" + M.plain(row.name).replace(/[\u200c\u200d]/g, ""), same = alike[drawn] || (alike[drawn] = [])
            var one = same.filter(function (n) { return n.name === row.name })[0]
            if (!one) same.push(one = { name: row.name, yours: false })
            if (row.place === "current" || row.place === "saved") one.yours = true
        }
        var now = {}
        for (var look in alike) {
            var yours = alike[look].filter(function (n) { return n.yours }), rest = alike[look].filter(function (n) { return !n.yours })
            yours.concat(rest).forEach(function (n, at) { if (at > 0) now["=" + n.name] = at + 1 })
        }
        if (JSON.stringify(now) !== JSON.stringify(numbers)) numbers = now
    }
    property var counted: []                // the cards this page has switched on
    onPaceChanged: count()
    function count() {
        var now = []
        for (var i = 0; i < rows.count; i++) {
            var row = rows.objectAt(i)
            if (row && row.card !== "" && now.indexOf(row.card) < 0) now.push(row.card)
        }
        setCounted(now)
    }
    function setCounted(now) {
        var before = counted
        counted = now
        now.forEach(function (card) {
            if (before.indexOf(card) < 0) { Speed.hold(card); meters[card] = Speed.meter(Date.now()) }
            source.setDeviceStatisticsRefreshRateMs(card, pace)
        })
        before.forEach(function (card) {
            if (now.indexOf(card) >= 0) return
            delete meters[card]
            if (Speed.release(card)) source.setDeviceStatisticsRefreshRateMs(card, 0)
        })
    }
    Component.onDestruction: { closing = true; setCounted([]) }
    Component.onCompleted: sort()

    property var meters: ({})
    property var speeds: ({})
    // `way` is rx or tx. Each is told apart: they arrive one after the other.
    function fed(card, way, bytes) { if (meters[card]) Speed.feed(meters[card][way], bytes, Date.now(), pace) }
    property Timer reading: Timer {
        running: wifi.counted.length > 0
        interval: wifi.pace
        repeat: true
        onTriggered: {
            var changed = Object.keys(wifi.speeds).length !== Object.keys(wifi.meters).length, now = {}
            for (var card in wifi.meters) {
                var m = wifi.meters[card]
                changed = Speed.read(m, Date.now(), wifi.pace) || changed
                now[card] = { known: m.known, heard: m.heard, active: m.active, down: m.down, up: m.up }
            }
            if (changed) wifi.speeds = now
        }
    }

    property Instantiator rows: Instantiator {
        model: wifi.networks
        delegate: QtObject {
            required property var model
            // The card of a connection in use, or nothing.
            readonly property string card: (wifi.isWifi(model) || wifi.isWired(model)) && wifi.inUse(model) && model.DevicePath || ""
            readonly property double received: model.RxBytes || 0
            readonly property double sent: model.TxBytes || 0
            readonly property string place: wifi.place(model)
            readonly property bool wireless: wifi.isWifi(model)
            readonly property bool started: wifi.busy(model)
            readonly property string name: wifi.name(model)
            readonly property int signalStrength: wifi.strength(model)
            readonly property string kind: wifi.kind(model)
            readonly property string point: wifi.point(model)
            property string pointBefore
            Component.onCompleted: pointBefore = point
            onKindChanged: Qt.callLater(wifi.sort)
            onPointChanged: { wifi.moved(name, pointBefore, point); pointBefore = point; Qt.callLater(wifi.sort) }
            onPlaceChanged: Qt.callLater(wifi.sort)
            onStartedChanged: Qt.callLater(wifi.sort)
            onNameChanged: Qt.callLater(wifi.sort)
            onSignalStrengthChanged: Qt.callLater(wifi.sort)
            onCardChanged: wifi.count()
            onReceivedChanged: wifi.fed(card, "rx", received)
            onSentChanged: wifi.fed(card, "tx", sent)
        }
        onObjectAdded: { wifi.count(); Qt.callLater(wifi.sort) }
        onObjectRemoved: { wifi.count(); Qt.callLater(wifi.sort) }
    }
}
