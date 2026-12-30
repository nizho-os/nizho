import QtQuick
import QtTest
import "../../desktop/plasma-statuspill/contents/ui" as Pill

// When the bar says "No internet" and "Sign-in needed": NetworkManager's word, nizhod's word, and how long it lasted.
// NetworkManager is a stand-in here (scripts/qml/fakes).
TestCase {
    id: test
    name: "Internet"

    readonly property int none: 1
    readonly property int page: 2
    readonly property int limited: 3
    readonly property int full: 4
    Component { id: internetC; Pill.Internet { calm: 160; sure: 60; dns: "Encrypted" } }
    Component { id: spyC; SignalSpy {} }

    function make(connectivity) {
        var net = createTemporaryObject(internetC, test)
        net.watcher.registered = true
        say(net, connectivity)
        return net
    }
    // The real module hands a number over wrapped, and its text is the number.
    function say(net, connectivity, step) {
        net.state.properties = { Connectivity: { toString: function () { return String(connectivity) } }, State: step || 20 }
    }
    // What was said between now and `ms` later, each once.
    function saidIn(net, ms) {
        var seen = [net.kind]
        for (var t = 0; t < ms; t += 10) { wait(10); if (seen[seen.length - 1] !== net.kind) seen.push(net.kind) }
        return seen
    }

    function test_each_word_of_networkmanager_data() {
        return [
            { tag: "unknown", nm: 0, dns: "Offline", kind: "" }, { tag: "no network", nm: none, dns: "Encrypted", kind: "no-network" },
            { tag: "a page", nm: page, dns: "Encrypted", kind: "sign-in" }, { tag: "limited, and nizhod too", nm: limited, dns: "Offline", kind: "no-internet" },
            { tag: "limited alone", nm: limited, dns: "Encrypted", kind: "" }, { tag: "encrypted DNS blocked", nm: limited, dns: "ServerUnreachable", kind: "" },
            { tag: "limited beside a VPN", nm: limited, dns: "VpnDns", kind: "" }, { tag: "all fine", nm: full, dns: "Encrypted", kind: "" },
            { tag: "a word of a later version", nm: 7, dns: "Offline", kind: "" }, { tag: "no number", nm: "x", dns: "Offline", kind: "" }
        ]
    }
    function test_each_word_of_networkmanager(c) {
        var net = make(c.nm)
        net.dns = c.dns
        var said = saidIn(net, 260)
        compare(said[said.length - 1], c.kind)
        verify(said.every(function (k) { return k === "" || k === c.kind }), said)
    }
    function test_a_change_of_networks_says_nothing_in_between() {
        var net = make(full)
        compare(net.held, full)
        // Sleep, or another network: gone, limited for a moment, there.
        say(net, none); wait(60); say(net, limited); wait(60); say(net, full)
        compare(saidIn(net, 260), [""])
        // Gone and back again and again.
        for (var i = 0; i < 6; i++) { say(net, none); wait(40); compare(net.kind, ""); say(net, full); wait(10); compare(net.kind, "") }
    }
    function test_a_network_on_its_way_gets_more_time_and_not_for_ever() {
        var net = make(full)
        say(net, none, 10); wait(120)
        say(net, none, 20); wait(120)
        say(net, none, 40); wait(120)
        compare(net.kind, "")
        say(net, full, 70)
        compare(saidIn(net, 200), [""])
        // A wrong password: it tries and tries.
        for (var i = 0; i < 12 && net.kind === ""; i++) { say(net, none, i % 2 ? 40 : 20); wait(100) }
        compare(net.kind, "no-network")
    }
    function test_flapping_does_not_hold_the_words_back() {
        var net = make(full)
        for (var i = 0; i < 8; i++) { say(net, i % 2 ? limited : none); wait(40) }
        net.dns = "Offline"
        verify(net.kind !== "")
    }
    function test_what_nizhod_found_as_well_is_not_waited_for() {
        var net = make(full)
        say(net, limited)
        compare(net.held, full)
        // It would be amber until then: a setting that cannot be checked, and nothing that says why.
        net.dns = "Offline"
        compare(net.kind, "no-internet")
        say(net, page)
        compare(net.kind, "sign-in")
    }
    function test_back_online_is_said_at_once_and_not_before_nizhod_has_looked() {
        var net = make(limited)
        net.dns = "Offline"
        tryCompare(net, "kind", "no-internet", 1000)
        say(net, full)
        // nizhod's answer is still the old one: the words stay rather than an amber moment.
        compare(net.kind, "no-internet")
        net.dns = "Encrypted"
        compare(net.kind, "")
        compare(net.held, full)
        // It never answers: not for long.
        say(net, limited); net.dns = "Offline"
        tryCompare(net, "held", limited, 1000)
        say(net, full)
        tryCompare(net, "kind", "", 1000)
    }
    function test_a_networkmanager_that_starts_again_or_is_gone_is_unknown() {
        var net = make(none)
        tryCompare(net, "kind", "no-network", 1000)
        net.watcher.registered = false
        wait(60)
        compare(net.kind, "no-network")
        tryCompare(net, "kind", "", 1000)
        net.watcher.registered = true
        tryCompare(net, "kind", "no-network", 1000)
    }
    function test_nizhod_is_read_again_after_a_change_and_then_left_alone() {
        var net = make(full), spy = createTemporaryObject(spyC, test, { target: net, signalName: "look" })
        net.again.stop()
        say(net, limited)
        compare(spy.count, 1)
        compare(net.again.interval, 1500)
        tryCompare(spy, "count", 2, 3000)
        compare(net.again.interval, 3500)
        net.again.round = 2
        compare(net.again.interval, 11000)
        net.again.triggered()
        compare(spy.count, 3)
        net.again.stop()
        wait(50)
        verify(!net.again.running)
        compare(spy.count, 3)
        // From before the change to the last look: longer than nizhod needs (5 + 6 + 3 seconds).
        verify(1500 + 3500 + 11000 > 14000 + 1500)
    }
}
