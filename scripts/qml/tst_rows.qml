import QtQuick
import QtTest
import "../../desktop/plasma-statuspill/contents/ui/Rows.js" as Rows

// The status pill's row states and the one wording for a setting that is not in place.
TestCase {
    name: "Rows"

    function test_one_vocabulary() {
        compare(Rows.stateOf("bool", false), "Needs attention")
        compare(Rows.stateOf("sandbox", "None"), "Needs attention")
        compare(Rows.stateOf("bool", true), "Configured")
        compare(Rows.stateOf("bool", undefined), "Unavailable")
    }
    function all(s) { return Rows.ROWS.map(function () { return s }) }
    function test_single_out_is_named() {
        var st = all(Rows.CONFIGURED)
        st[5] = Rows.NOT_SET
        compare(Rows.singleOut(st), "Firewall")
    }
    function test_nothing_out_or_two_out_names_nothing() {
        compare(Rows.singleOut(all(Rows.CONFIGURED)), "")
        var st = all(Rows.CONFIGURED)
        st[5] = Rows.NOT_SET
        st[1] = Rows.NOT_SET
        compare(Rows.singleOut(st), "")
    }
    function test_dns_needing_attention_alone_is_named_without_claiming_it_is_off() {
        var vals = ["Plaintext", "Degraded", "PausedForSignIn", "ServerUnreachable"]
        for (var i = 0; i < vals.length; i++) {
            var st = all(Rows.CONFIGURED)
            st[0] = Rows.stateOf("dns", vals[i])
            compare(st[0], "Needs attention", vals[i])
            compare(Rows.singleOut(st), "Encrypted DNS (DoT)", vals[i])
        }
        var off = all(Rows.CONFIGURED)
        off[0] = Rows.stateOf("dns", "Offline")
        compare(Rows.singleOut(off), "")
    }
    function test_unclear_or_stale_is_not_named() {
        var st = all(Rows.CONFIGURED)
        st[5] = Rows.UNAVAILABLE
        compare(Rows.singleOut(st), "")
        st[5] = "Not recently checked"
        compare(Rows.singleOut(st), "")
    }
    // What nizhod says about the choices a person made (the Settings property).
    function state(id, value, entries) {
        for (var i = 0; i < Rows.ROWS.length; i++) if (Rows.ROWS[i].id === id) return Rows.stateWith(Rows.ROWS[i], value, Rows.entries(entries))
    }
    function dns(more) {
        var e = { id: "dns", chosen: "yes", here: "typed", here_own: "192.168.1.5", encrypted: "no", test: "answered" }
        for (var k in more) e[k] = more[k]
        return e
    }
    function test_a_choice_is_changed_and_no_fault() {
        var name = { id: "hostname", chosen: "yes", in_use: "asha-laptop" }
        compare(state("hostname", true, [name]), "Changed from default")
        compare(state("hostname", true, [{ id: "hostname", chosen: "no" }]), Rows.CONFIGURED)
        // A port that was kept open, and one that is still asked about.
        compare(state("firewall", true, [{ id: "firewall", chosen: "yes" }]), "Changed from default")
        compare(state("firewall", false, [{ id: "firewall", chosen: "no" }]), Rows.ATTENTION)
        // No usable name, or a service that does not say.
        compare(state("hostname", false, [name]), Rows.ATTENTION)
        compare(state("hostname", undefined, [name]), Rows.UNAVAILABLE)
        compare(state("hostname", true, undefined), Rows.CONFIGURED)
        compare(state("firewall", true, [name]), Rows.CONFIGURED)
        compare(state("ipv6", true, [name, { id: "ipv6", chosen: "yes", dev: "wlan0" }]), "Changed from default")
        compare(state("ipv6", true, [{ id: "ipv6", chosen: "no", in_use: "on" }]), Rows.CONFIGURED)
        // Set up, but this network has given no temporary address.
        compare(state("ipv6", true, [{ id: "ipv6", chosen: "no", in_use: "none", dev: "wlan0" }]), "No temporary address")
        compare(state("ipv6", true, [{ id: "ipv6", chosen: "no", in_use: "none" }, { id: "ipv6", chosen: "yes" }]), "Changed from default")
        compare(state("ipv6", false, [{ id: "ipv6", chosen: "yes" }]), Rows.ATTENTION)
        compare(state("dns", "Encrypted", [dns({ encrypted: "yes" })]), "Changed from default")
        compare(state("dns", "ForcedPlaintext", [dns({})]), "Changed, not encrypted")
        compare(state("dns", "ForcedPlaintext", [dns({ here: "allowed" }), dns({ encrypted: "yes" })]), "Changed, not encrypted")
        // The server does not answer; it is not asked here; a VPN's is; an older service.
        compare(state("dns", "ForcedPlaintext", [dns({ test: "failed" })]), Rows.ATTENTION)
        compare(state("dns", "Encrypted", [dns({ here: "", here_own: "" })]), Rows.CONFIGURED)
        compare(state("dns", "VpnDns", [dns({})]), Rows.VPN_DNS)
        compare(state("dns", "Plaintext", [dns({})]), Rows.ATTENTION)
        // Allowed by the person, also when the service does not say where: a choice, as in Settings.
        compare(state("dns", "ForcedPlaintext", []), "Changed, not encrypted")
        compare(state("dns", "ForcedPlaintext", [{ id: "dns", chosen: "yes", here: "allowed", own: "192.168.1.1", test: "answered" }]), "Changed, not encrypted")
        compare(state("dns", "ForcedPlaintext", [{ id: "dns", chosen: "yes", here: "allowed", own: "192.168.1.1", test: "failed" }]), Rows.ATTENTION)
        // Two networks: more than one server is asked, or nobody can tell which one is to be.
        compare(state("dns", "ForcedPlaintext", [dns({ beside_network: "yes" })]), Rows.ATTENTION)
        compare(state("dns", "Encrypted", [dns({ here_own: "", decides: "unknown" })]), Rows.ATTENTION)
        compare(state("dns", "Encrypted", [dns({ here_own: "", decides: "no" })]), Rows.CONFIGURED)
        // Asked beside a VPN that brings its own DNS server.
        compare(state("dns", "ForcedPlaintext", [{ id: "dns", chosen: "yes", here: "allowed", own: "192.168.1.1", beside_vpn: "yes" }]), Rows.ATTENTION)
    }
    function test_a_missing_choice_is_to_be_decided_and_no_fault() {
        var gone = { id: "hostname", chosen: "no", in_use: "nizho", missing: "asha-laptop" }
        compare(state("hostname", true, [gone]), "Your choice is missing")
        compare(state("hostname", false, [gone]), Rows.ATTENTION)
        compare(state("dns", "Encrypted", [gone]), Rows.CONFIGURED)
        compare(state("dns", "Encrypted", [{ id: "dns", chosen: "no", missing: "allowed" }]), Rows.MISSING)
        var st = all(Rows.CONFIGURED)
        st[2] = Rows.MISSING
        compare(Rows.level(st), "changed")
        compare(Rows.words(st), "5 of 6 in place, 1 to decide")
        compare(Rows.singleOut(st), "")
        st[0] = Rows.MISSING; st[3] = Rows.CHANGED; st[5] = Rows.ATTENTION
        compare(Rows.words(st), "2 of 6 in place, 1 changed, 2 to decide, 1 needs attention")
        compare(Rows.singleOut(st), "Firewall")
    }

    function test_changed_is_counted_apart() {
        var st = all(Rows.CONFIGURED)
        compare(Rows.level(st), "ok")
        compare(Rows.words(st), "6 of 6 settings in place")
        st[2] = Rows.CHANGED
        compare(Rows.level(st), "changed")
        compare(Rows.words(st), "5 of 6 in place, 1 changed")
        compare(Rows.singleOut(st), "")
        // Something that needs attention is named, whatever was changed.
        st[5] = Rows.ATTENTION
        compare(Rows.level(st), "partial")
        compare(Rows.words(st), "4 of 6 in place, 1 changed, 1 needs attention")
        compare(Rows.singleOut(st), "Firewall")
        st[1] = Rows.ATTENTION
        compare(Rows.words(st), "3 of 6 in place, 1 changed, 2 need attention")
        st[2] = Rows.CONFIGURED
        compare(Rows.words(st), "4 of 6 in place")
        st = all(Rows.CONFIGURED); st[0] = Rows.VPN_DNS; st[2] = Rows.CHANGED_PLAIN
        compare(Rows.level(st), "partial")
    }
    function test_the_choices_arrive_wrapped_or_not() {
        var plain = [{ id: "hostname", chosen: "yes" }]
        compare(Rows.entries(plain)[0].chosen, "yes")
        compare(Rows.entries([{ id: { value: "hostname" }, chosen: { value: "yes" } }])[0].chosen, "yes")
        compare(Rows.entries({ value: plain })[0].id, "hostname")
        compare(Rows.entries(undefined).length, 0)
        compare(Rows.entries("x").length, 0)
    }
}
