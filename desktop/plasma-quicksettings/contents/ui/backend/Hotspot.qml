// The hotspot, through its own service only (nizho-shell/nizho-hotspot, docs/HOTSPOT-DBUS.md). Nothing here
// talks to NetworkManager.
//
// Every call is answered later, never waited for, and has a time limit here: the desktop goes on when the service
// or the network service hangs, and the page says that no answer came. Nobody having the name on the bus means off;
// watching the name does not start the service, opening the page does.
//
// The password and the text of the code to scan stay in memory, only while a page asks for them (leave()).
// They are never logged.
//
// plasma-api: org.kde.plasma.workspace.dbus Properties properties
// plasma-api: org.kde.plasma.workspace.dbus DBusServiceWatcher registered
// plasma-api: org.kde.plasma.workspace.dbus SessionBus asyncCall
// plasma-api: org.kde.plasma.workspace.dbus DBusPendingReply isError error value finished
// plasma-api-strings: org.kde.plasma.workspace.dbus watchedService
// plasma-api-lib: org.kde.plasma.workspace.dbus libKF6ConfigCore.so
//
// SPDX-License-Identifier: GPL-3.0-or-later

import QtQuick
import org.kde.plasma.workspace.dbus as DBus
import "../HotspotWords.js" as H
import "../MenuText.js" as M

QtObject {
    id: hotspot

    // off, starting, on, stopping; "" while the service is there but has not said yet
    readonly property string state: !watcher.registered ? (wanted ? "starting" : "off")
                                  : told === "off" && wanted ? "starting" : told !== "" ? told : last
    readonly property bool running: state === "starting" || state === "on" || state === "stopping"
    property string last                    // what it said last, while it runs and is asked again; "" after off
    property bool missed: false             // it is there and has not said anything within the limit
    // The service leaves soon after the hotspot is off, so one that is there and says nothing may well have it on.
    readonly property bool present: running || missed
    property string name                    // the network's name, once the service has said it
    property int minutes: 0                 // it turns itself off after this long with no device, 0 for never
    property string reason                  // why it went off by itself: idle, sleep, ended
    property string failure                 // the word of the error that ended the last start
    property bool silent: false             // no answer within the limit

    // GetSituation, or null until it has been asked: can, wifi, internet, meeting
    property var situation: null
    property ListModel devices: ListModel {}
    property ListModel blocked: ListModel {}
    property bool listed: false             // the devices were read since it came on
    property string listError               // the word of the error when they could not be read
    property var blockedSet: ({})           // by address
    property var work: ({})                 // by address: "block", "again" (it is on the list) or "unblock" while that runs
    property var trouble: ({})              // by address: the word of the error that ended it
    property string notice                  // the word of an error whose device is not in the lists any more
    property string undone                  // name of a device that is unblocked but may still be refused
    property bool changing: false           // the name or the password is being changed

    property string password
    property string code

    // Something changed that a screen reader should say.
    signal said(string text)

    function w(key, values) { return H.fill(i18n(H.words[key]), values) }
    function sentence(word) { return word === "NoAnswer" ? w("no_answer") : w(H.words["error_" + word] ? "error_" + word : "error_Internal") }
    function nameOf(device) { return M.plain(device.name) || w("unnamed") }       // a stranger chose it

    // --- the bus ---
    readonly property string bus: "org.nizho.Hotspot"
    property QtObject watcher: DBus.DBusServiceWatcher {
        busType: DBus.BusType.Session; watchedService: hotspot.bus
        onRegisteredChanged: if (!registered) { hotspot.last = ""; hotspot.missed = false }
    }
    onSilentChanged: if (silent && watcher.registered && told === "") missed = true
    // Made only while somebody has the name: reading a property would start the service.
    property Instantiator reader: Instantiator {
        active: hotspot.watcher.registered
        delegate: DBus.Properties {
            busType: DBus.BusType.Session
            service: hotspot.bus; path: "/org/nizho/Hotspot"; iface: "org.nizho.Hotspot1"
        }
    }
    readonly property var values: reader.object
    // One property for each: a longer expression that reads the bus itself misses the first answer.
    readonly property string told: values ? word(values.properties.State) : ""
    readonly property string toldName: values ? word(values.properties.Name) : ""
    readonly property string toldMinutes: values ? word(values.properties.AutoOffMinutes) : ""
    readonly property string toldReason: values ? word(values.properties.OffReason) : ""
    readonly property string toldError: values ? word(values.properties.LastError) : ""
    function word(value) { value = plain(value); return value === undefined || value === null ? "" : String(value) }
    onToldNameChanged: if (toldName !== "") name = toldName
    onToldMinutesChanged: if (toldMinutes !== "") minutes = Number(toldMinutes)
    // The service leaves a few seconds after it went off and comes back with no reason, so the last one is kept
    // until the hotspot is turned on again.
    onToldReasonChanged: keepReason()
    onToldErrorChanged: keepReason()
    function keepReason() {
        if (toldReason === "failed") { if (toldError !== "") failure = toldError }
        else if (toldReason !== "") reason = toldReason === "user" ? "" : toldReason
    }
    property bool wanted: false             // TurnOn was asked for, and nothing has been said yet
    onToldChanged: {
        if (told === "") return
        silent = false
        missed = false
        last = told === "off" ? "" : told
        if (told !== "off") wanted = false
        if (told === "starting" || told === "on") { reason = ""; failure = "" }
        if (told !== "on") { listed = false; listError = ""; code = "" }
        if (told === "starting" || told === "off") devices.clear()
        if (told === "on") said(w("hotspot_is_on"))
    }
    // A start, a stop or the first reading that never ends.
    property Timer stuck: Timer {
        interval: hotspot.state === "" ? 10000 : 60000
        running: hotspot.state !== "off" && hotspot.state !== "on" && !hotspot.wanted
        onTriggered: hotspot.silent = true
    }

    // --- calls ---
    property Component limitMaker: Component { Timer { running: true } }
    // `then(value, word)`: word is "" when it worked, "NoAnswer" when the limit passed or the bus gave up, else the
    // word of the service's own error.
    function call(member, args, signature, limit, then) {
        var ended = false
        var timer = limitMaker.createObject(hotspot, { interval: limit })
        function end(value, word) {
            if (ended) return
            ended = true
            timer.destroy()
            then(value, word)
        }
        timer.triggered.connect(function () { end(null, "NoAnswer") })
        var reply = DBus.SessionBus.asyncCall({ service: bus, path: "/org/nizho/Hotspot", iface: "org.nizho.Hotspot1",
                                                member: member, arguments: args, signature: signature })
        reply.finished.connect(function () {
            if (!reply.isError) { end(plain(reply.value), ""); return }
            var own = String(reply.error.name).match(/^org\.nizho\.Hotspot1\.Error\.(\w+)$/)
            end(null, own ? own[1] : "NoAnswer")
        })
    }
    // The bus module wraps every text and number it reads.
    function plain(v) {
        if (v === null || v === undefined || typeof v !== "object") return v
        if (v.value !== undefined) return v.value
        if (typeof v.length === "number") { var list = []; for (var i = 0; i < v.length; i++) list.push(plain(v[i])); return list }
        var map = {}
        for (var key in v) map[key] = plain(v[key])
        return map
    }
    function put(map, key, value) {
        var next = Object.assign({}, map)
        if (value === undefined) delete next[key]
        else next[key] = value
        return next
    }

    // --- reading, while a page shows ---
    property int open: 0                    // calls of look() without an answer
    function look() {
        if (open > 0) return
        open++
        call("GetSituation", [], "", 10000, function (value, word) {
            open--
            if (word !== "") { silent = true; return }
            silent = false
            situation = value
        })
        if (state === "on") readDevices()
    }
    property bool reading: false
    function readDevices(then) {
        if (reading) { if (then) then(); return }
        reading = true
        call("GetDevices", [], "", 12000, function (value, word) {
            reading = false
            if (told === "on") {
                listError = word
                if (word === "") {
                    // Not said is not known.
                    value.forEach(function (d) { d.stopped = d.stopped === true })
                    countNames(value)
                    sync(devices, value, ["address", "ip", "name", "seconds", "stopped"])
                    listed = true
                }
            }
            if (then) then()
        })
    }
    function readBlocked(then) {
        call("GetBlocked", [], "", 10000, function (value, word) {
            if (word === "") {
                var set = {}
                for (var i = 0; i < value.length; i++) set[value[i].address] = true
                sync(blocked, value, ["address", "name", "when"])
                blockedSet = set
            }
            if (then) then()
        })
    }
    // A device chooses its own name, so two can have the same one.
    property var shared: ({})               // the names that more than one device has now
    function countNames(rows) {
        var seen = {}, twice = {}
        for (var i = 0; i < rows.length; i++) {
            var name = "=" + nameOf(rows[i])
            if (seen[name]) twice[name] = true
            seen[name] = true
        }
        shared = twice
    }
    function isShared(name) { return shared["=" + name] === true }
    // Rows stay the same objects, so an open question and the keyboard stay where they are.
    function sync(model, rows, keys) {
        for (var i = 0; i < rows.length; i++) {
            var row = {}
            for (var k = 0; k < keys.length; k++) row[keys[k]] = rows[i][keys[k]]
            var at = i
            while (at < model.count && model.get(at).address !== row.address) at++
            if (at === model.count) model.insert(i, row)
            else { if (at !== i) model.move(at, i, 1); model.set(i, row) }
        }
        if (model.count > rows.length) model.remove(rows.length, model.count - rows.length)
    }
    property int secretAsked: 0             // 0 while the password is hidden, else the number of the call for it
    property int secretCalls: 0
    function askPassword() {
        var mine = secretAsked = ++secretCalls
        call("GetPassword", [], "", 10000, function (value, word) {
            if (mine !== secretAsked) return
            if (word === "") password = value
            else secretAsked = 0
        })
    }
    function hidePassword() { secretAsked = 0; password = "" }
    function askCode() {
        var mine = asked
        call("GetJoinCode", [], "", 10000, function (value, word) { if (word === "" && mine === asked && told === "on") code = value })
    }
    property int asked: 0
    // The page that shows, so that the one it came from cannot take its answers away as it goes.
    property var page: null
    function take(who) { page = who; drop() }
    function leave(who) { if (page === who) { page = null; failure = ""; drop() } }
    // Nothing a page had asked for stays, not even an answer that is still on its way.
    function drop() {
        asked++
        hidePassword()
        code = ""
        undone = ""
        notice = ""
        trouble = {}
    }

    // --- doing ---
    function turnOn() {
        if (running) return
        reason = ""
        failure = ""
        silent = false
        wanted = true
        // The answer comes when it is on, and a slow start can outlast the bus's own limit: `State` says how it goes.
        call("TurnOn", [], "", 60000, function (value, word) {
            wanted = false
            if (word === "") return
            if (word === "NoAnswer" ? told === "" || told === "off" : told !== "on") failure = word
            if (failure !== "") said(sentence(failure))
        })
    }
    function turnOff() { call("TurnOff", [], "", 30000, function (value, word) { if (word === "NoAnswer") silent = true }) }
    function again() {
        silent = false
        failure = ""
        // Read everything anew from whoever has the name now.
        reader.active = false
        reader.active = Qt.binding(function () { return watcher.registered })
        look()
    }

    function block(address) { change(address, blockedSet[address] === true ? "again" : "block", "Block", "NotJoined") }
    function unblock(address) { change(address, "unblock", "Unblock", "NotBlocked") }
    function change(address, what, member, left) {
        var name = ""
        for (var i = 0; i < blocked.count; i++) if (blocked.get(i).address === address) name = nameOf(blocked.get(i))
        notice = ""
        undone = ""
        trouble = put(trouble, address, undefined)
        work = put(work, address, what)
        said(w(what === "unblock" ? "unblocking" : "blocking"))
        call(member, [address], "(s)", 40000, function (value, word) {
            if (word === left) notice = word
            else if (word !== "") trouble = put(trouble, address, word)
            else if (value === "after-restart") undone = name
            // The lists say what is true now, whatever the answer was.
            readBlocked(function () {
                readDevices(function () {
                    work = put(work, address, undefined)
                    if (word !== "") said(sentence(word))
                    else if (value === "traffic-stopped") said(w("still") + ". " + w("still_text"))
                    else if (value === "after-restart") said(w("unblocked", { name: name }) + ". " + w("unblocked_text"))
                    else said(w(what === "unblock" ? "unblocked" : "blocked", { name: name }))
                })
            })
        })
    }

    // A new name or password. While on, the hotspot restarts before the answer comes.
    function setName(value) { save("SetName", [value], "(s)") }
    function setPassword(value) { save("SetPassword", [value], "(s)") }
    function newPassword() { save("NewPassword", [], "") }
    property string saveError               // the word of the error of the last one
    signal saved()
    function save(member, args, signature) {
        if (changing) return
        changing = true
        saveError = ""
        call(member, args, signature, 60000, function (value, word) {
            changing = false
            // The old password is not the one to show any more. It may have been hidden meanwhile, or its page gone.
            password = ""
            if (secretAsked > 0) askPassword()
            // A slow restart outlasts the bus's own limit: `State` says how it goes.
            if (word === "NoAnswer" && told === "starting") word = ""
            saveError = word
            if (word === "") saved()
            else said(sentence(word))
        })
    }
}
