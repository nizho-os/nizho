import QtQuick
import QtTest
import "../../desktop/plasma-dot-privacy/contents/ui/text.js" as P
import "../../desktop/plasma-dot-privacy/contents/ui/Captures.js" as C

TestCase {
    name: "DotPrivacyText"

    function i18n(s) {
        var args = Array.prototype.slice.call(arguments, 1)
        return s.replace(/%(\d)/g, function (m, n) { return args[n - 1] })
    }
    function i18np(one, many, n) { return i18n(n === 1 ? one : many, n) }
    readonly property var ok: ({ DnsStatus: "Encrypted", Firewall: true, PhoneLinkAtHome: false, RemoteLoginAtHome: false, LastCheck: 1000 })
    function st(captures, nizhod, recent, now) { return { captures: captures, nizhod: nizhod, recent: recent || ({}), now: now || 0 } }
    function cap(kind, name, source) { return { app_id: null, kind: kind, name: name, path: null, since: 0, source: source || "program" } }
    function texts(s) { return P.rows(s, i18n, i18np).map(function (r) { return r.label + "=" + r.text }) }

    function test_all_quiet_says_none_seen_and_never_not_in_use() {
        var r = texts(st([], ok))
        compare(r.join("|"), "CAMERA=NONE SEEN|MICROPHONE=NONE SEEN|SCREEN=NONE SEEN|ENCRYPTED DNS=ON|FIREWALL=ON")
        compare(P.caption(st([], ok), i18n), "PRIVACY")
        verify(!/NOT IN USE/.test(JSON.stringify(P.rows(st([], ok), i18n, i18np))))
    }
    function test_camera_in_use_shows_the_name_read_from_the_process() {
        var s = st([cap("camera", "Firefox", "program")], ok)
        var row = P.rows(s, i18n, i18np)[0]
        compare(row.kind, "use"); compare(row.text, "Firefox"); compare(row.icon, "camera"); compare(row.tint, "kind")
        compare(P.caption(s, i18n), "PRIVACY")
    }
    function test_a_name_the_app_gave_itself_is_quoted_and_the_caption_says_so() {
        var s = st([cap("microphone", "VoxRec", "app")], ok)
        var row = P.rows(s, i18n, i18np)[1]
        compare(row.text, "\"VoxRec\""); compare(row.icon, "mic")
        compare(P.caption(s, i18n), "PRIVACY · NAMED BY APP")
        verify(/named by the app/.test(row.spoken))
    }
    function test_screen_sharing_is_its_own_row_with_its_own_icon_and_colour() {
        var s = st([cap("screen", "OBS Studio", "portal")], ok)
        var row = P.rows(s, i18n, i18np)[2]
        compare(row.label, "SCREEN"); compare(row.kind, "use"); compare(row.icon, "monitor"); compare(row.capture, "screen")
        compare(C.colour("screen", true), "#2c5fb3"); compare(C.colour("screen", false), "#4f8fe0")
        compare(P.rows(st([], ok), i18n, i18np)[2].text, "NONE SEEN")
    }
    function test_only_a_self_given_name_has_a_tooltip() {
        compare(P.rows(st([cap("camera", "Zoom", "app")], ok), i18n, i18np)[0].hint, "A name an app gave itself. It was not checked.")
        compare(P.rows(st([cap("camera", "Zoom", "program")], ok), i18n, i18np)[0].hint, "")
        compare(P.rows(st([], ok), i18n, i18np)[0].hint, undefined)
    }
    // D1, D2: a reading that did not arrive or is damaged is UNKNOWN, never NONE SEEN.
    function test_readCaptures_is_null_unless_a_good_list_arrived() {
        compare(P.readCaptures(false, "[]"), null)
        compare(P.readCaptures(true, undefined), null)
        compare(P.readCaptures(true, null), null)
        compare(P.readCaptures(true, "[not json"), null)
        compare(P.readCaptures(true, "{}"), null)
        compare(P.readCaptures(true, "\"x\""), null)
        compare(P.readCaptures(true, "[]").length, 0)
        compare(P.readCaptures(true, JSON.stringify([cap("camera", "Zoom")])).length, 1)
        compare(texts(st(P.readCaptures(true, undefined), ok))[0], "CAMERA=UNKNOWN")
        compare(texts(st(P.readCaptures(true, "[oops"), ok))[1], "MICROPHONE=UNKNOWN")
        compare(texts(st(P.readCaptures(true, "[]"), ok))[0], "CAMERA=NONE SEEN")
    }
    function test_captures_parse_strict_is_in_the_shared_parser() {
        compare(C.parseStrict("[oops"), null)
        compare(C.parseStrict("{}"), null)
        compare(C.parse("[oops").length, 0)   // the bar pill keeps its own behaviour
    }
    // D3: two different programs with one name are two captures.
    function test_two_programs_with_the_same_name_are_counted_twice() {
        var a = { app_id: null, kind: "camera", name: "zoom", path: "/opt/zoom/zoom", since: 0, source: "program" }
        var b = { app_id: null, kind: "camera", name: "zoom", path: "/home/u/.cache/zoom", since: 0, source: "program" }
        compare(P.rows(st([b, a], ok), i18n, i18np)[0].text, "zoom +1")
        compare(P.rows(st([a, Object.assign({}, a)], ok), i18n, i18np)[0].text, "zoom")   // the same capture twice is one
    }
    function test_a_self_named_holder_marks_the_row_even_when_it_is_not_first() {
        var p = cap("camera", "Zoom", "program"), s = cap("camera", "Zoom", "app")
        var row = P.rows(st([p, s], ok), i18n, i18np)[0]
        verify(row.hint !== "" && row.hint !== undefined)
        compare(P.caption(st([p, s], ok), i18n), "PRIVACY · NAMED BY APP")
    }
    // Low: a program from outside /usr and /opt cannot pass for a system one.
    function test_a_program_from_outside_the_system_folders_is_marked() {
        var home = { app_id: null, kind: "microphone", name: "nizho-settings", path: "/home/u/.local/bin/nizho-settings", since: 0, source: "program" }
        var sys = { app_id: null, kind: "microphone", name: "nizho-settings", path: "/usr/bin/nizho-settings", since: 0, source: "program" }
        var row = P.rows(st([home], ok), i18n, i18np)[1]
        verify(row.hint.indexOf("/usr") >= 0, row.hint)
        compare(P.caption(st([home], ok), i18n), "PRIVACY · USER PROGRAM")
        compare(P.rows(st([sys], ok), i18n, i18np)[1].hint, "")
        compare(P.caption(st([sys], ok), i18n), "PRIVACY")
    }
    // Low: nizhod readings that were never taken, or are old, are UNKNOWN.
    function test_nizhod_before_its_first_check_or_when_stale_is_unknown() {
        function fw(n, now) { return P.rows(st([], n, ({}), now), i18n, i18np)[4].text }
        function dns(n, now) { return P.rows(st([], n, ({}), now), i18n, i18np)[3].text }
        var first = { DnsStatus: "Encrypted", Firewall: false, LastCheck: 0 }
        compare(fw(first, 5000), "UNKNOWN"); compare(dns(first, 5000), "UNKNOWN")
        var fresh = { DnsStatus: "Encrypted", Firewall: true, LastCheck: 1000 }
        compare(fw(fresh, 1100 * 1000), "ON")
        compare(fw(fresh, 1180 * 1000), "ON")
        compare(fw(fresh, 1181 * 1000), "UNKNOWN"); compare(dns(fresh, 1181 * 1000), "UNKNOWN")
        compare(fw({ DnsStatus: "Encrypted", Firewall: true }, 5000), "UNKNOWN")   // no LastCheck at all
        compare(P.caption(st([], { DnsStatus: "PausedForSignIn", Firewall: true, LastCheck: 1000 }, ({}), 1181 * 1000), i18n), "PRIVACY")
    }
    function test_two_apps_show_the_first_and_a_count() {
        var s = st([cap("camera", "Zoom"), cap("camera", "Firefox"), cap("camera", "Zoom")], ok)
        compare(P.rows(s, i18n, i18np)[0].text, "Zoom +1")
    }
    function test_a_missing_name_falls_back_to_the_app_id_then_an_app() {
        compare(P.rows(st([{ kind: "camera", app_id: "org.x.Y", name: "", source: "portal" }], ok), i18n, i18np)[0].text, "org.x.Y")
        compare(P.rows(st([{ kind: "camera", app_id: null, name: "", source: "program" }], ok), i18n, i18np)[0].text, "An app")
    }
    function test_recently_used_lasts_fifteen_seconds_and_goes_grey() {
        var t0 = 1000000
        var inUse = st([cap("camera", "Firefox")], ok, {}, t0)
        var h = P.track({}, inUse.captures, {}, t0)
        compare(h.holders.camera.name, "Firefox")
        var stopped = P.track(h.holders, [], h.recent, t0 + 1000)
        compare(stopped.recent.camera.until, t0 + 1000 + 15000)
        var row = P.rows(st([], ok, stopped.recent, t0 + 5000), i18n, i18np)[0]
        compare(row.text, "RECENTLY USED"); compare(row.tint, "sub")
        row = P.rows(st([], ok, stopped.recent, t0 + 16000), i18n, i18np)[0]
        compare(row.text, "NONE SEEN")
        // The next reading after the window drops it; used again clears it at once.
        var later = P.track(stopped.holders, [], stopped.recent, t0 + 20000)
        compare(Object.keys(later.recent).length, 0)
        var again = P.track(stopped.holders, [cap("camera", "Firefox")], stopped.recent, t0 + 3000)
        compare(Object.keys(again.recent).length, 0)
    }
    function test_no_reading_from_the_capture_service_is_unknown_and_remembers_nothing() {
        var s = st(null, ok)
        compare(texts(s).slice(0, 3).join("|"), "CAMERA=UNKNOWN|MICROPHONE=UNKNOWN|SCREEN=UNKNOWN")
        compare(P.rows(s, i18n, i18np)[0].kind, "chip")
        var t = P.track({ camera: { name: "x", quoted: false, more: 0 } }, null, {}, 5)
        compare(Object.keys(t.recent).length, 0)
    }
    function test_silent_nizhod_is_unknown_and_never_on_but_camera_and_mic_still_show() {
        var s = st([cap("camera", "Firefox")], null)
        var r = texts(s)
        compare(r[0], "CAMERA=Firefox")
        compare(r[3], "ENCRYPTED DNS=UNKNOWN")
        compare(r[4], "FIREWALL=UNKNOWN")
        // A property nizhod did not send is the same.
        compare(texts(st([], {}))[4], "FIREWALL=UNKNOWN")
        compare(texts(st([], { DnsStatus: undefined, Firewall: undefined }))[3], "ENCRYPTED DNS=UNKNOWN")
    }
    function test_dns_states() {
        function dns(v) { return P.rows(st([], { DnsStatus: v, Firewall: true, LastCheck: 1000 }), i18n, i18np)[3] }
        compare(dns("Encrypted").text, "ON"); compare(dns("Encrypted").kind, "on")
        compare(dns("PausedForSignIn").text, "PAUSED"); compare(dns("PausedForSignIn").kind, "chip")
        compare(dns("ServerUnreachable").text, "NOT REACHED")
        compare(dns("Plaintext").text, "NOT ON"); compare(dns("Degraded").text, "NOT ON"); compare(dns("Plaintext").kind, "chip")
        // The person allowed it here, or a VPN brings its own server: known, and no fault.
        compare(dns("ForcedPlaintext").text, "OFF HERE"); compare(dns("ForcedPlaintext").kind, "chosen")
        compare(dns("ForcedPlaintext").spoken, "off on this network, as you chose")
        compare(dns("VpnDns").text, "VPN'S DNS"); compare(dns("VpnDns").kind, "vpn")
        compare(dns("VpnDns").spoken, "the VPN's DNS server answers")
        compare(dns("Offline").text, "UNKNOWN"); compare(dns("Error").text, "UNKNOWN"); compare(dns("Whatever").text, "UNKNOWN")
        compare(P.caption(st([], { DnsStatus: "PausedForSignIn", Firewall: true, LastCheck: 1000 }), i18n), "PRIVACY · SIGN-IN PAGE")
    }
    // A DNS server of the person's own, from nizhod's Settings: the same rules as in the top bar's Rows.js.
    function test_a_dns_server_of_your_own() {
        function dns(value, entry) { return P.rows(st([], { DnsStatus: value, Firewall: true, LastCheck: 1000, DnsOwn: P.ownDns(entry ? [entry] : []) }), i18n, i18np)[3] }
        var typed = { id: "dns", here: "typed", here_own: "10.0.2.53", test: "answered" }
        compare(dns("Encrypted", typed).text, "ON"); compare(dns("Encrypted", typed).spoken, "on, with the DNS server you chose")
        compare(dns("ForcedPlaintext", typed).text, "OFF HERE"); compare(dns("ForcedPlaintext", typed).kind, "chosen")
        var silent = Object.assign({}, typed, { test: "failed" })
        for (var v of ["Encrypted", "ForcedPlaintext"]) {
            compare(dns(v, silent).text, "NOT REACHED"); compare(dns(v, silent).kind, "chip")
            compare(dns(v, silent).spoken, "the last test lookup at the DNS server you chose failed")
        }
        var beside = { id: "dns", here: "allowed", here_own: "10.0.2.53", beside_vpn: "yes" }
        compare(dns("ForcedPlaintext", beside).text, "BESIDE VPN"); compare(dns("ForcedPlaintext", beside).kind, "chip")
        // Values that arrive wrapped, another setting, and nonsense.
        compare(P.ownDns({ value: [{ id: { value: "dns" }, here: { value: "typed" }, here_own: { value: "x" }, test: { value: "failed" } }] }), "failed")
        compare(P.ownDns([{ id: "hostname", chosen: "yes", test: "failed" }]), "")
        for (var bad of [undefined, null, "x", 7, {}, [null], [7]]) compare(P.ownDns(bad), "")
    }
    function test_firewall_states_and_exceptions() {
        function fw(n) { return P.rows(st([], n), i18n, i18np)[4] }
        compare(fw({ DnsStatus: "Encrypted", Firewall: true, LastCheck: 1000 }).text, "ON")
        compare(fw({ DnsStatus: "Encrypted", Firewall: false, LastCheck: 1000 }).text, "NOT ON")
        var one = { DnsStatus: "Encrypted", Firewall: true, PhoneLinkAtHome: true, RemoteLoginAtHome: false, LastCheck: 1000 }
        compare(fw(one).text, "ON · 1 EXCEPTION")
        compare(P.caption(st([], one), i18n), "PRIVACY · HOME NETWORK")
        var two = { DnsStatus: "Encrypted", Firewall: true, PhoneLinkAtHome: true, RemoteLoginAtHome: true, LastCheck: 1000 }
        compare(fw(two).text, "ON · 2 EXCEPTIONS")
        // Exceptions with the firewall off are not reported as exceptions of an on firewall.
        var off = { DnsStatus: "Encrypted", Firewall: false, PhoneLinkAtHome: true, LastCheck: 1000 }
        compare(fw(off).text, "NOT ON")
        compare(P.caption(st([], off), i18n), "PRIVACY")
    }
    function test_caption_priority_is_sign_in_then_home_then_named_by_app() {
        var quoted = [cap("microphone", "VoxRec", "app")]
        var both = { DnsStatus: "PausedForSignIn", Firewall: true, PhoneLinkAtHome: true, LastCheck: 1000 }
        compare(P.caption(st(quoted, both), i18n), "PRIVACY · SIGN-IN PAGE")
        compare(P.caption(st(quoted, { DnsStatus: "Encrypted", Firewall: true, PhoneLinkAtHome: true, LastCheck: 1000 }), i18n), "PRIVACY · HOME NETWORK")
        compare(P.caption(st(quoted, ok), i18n), "PRIVACY · NAMED BY APP")
    }
    function test_every_line_fits_the_tile_at_the_narrowest_label_scale() {
        // 2.4 px a cell at 125 %: 360 px holds 21 characters, 22 spill 10 px into the 20 px padding; a label and its value share one row, so the pair must fit.
        var states = [st([], ok), st([cap("camera", "Firefox")], ok), st([cap("microphone", "VoxRec", "app")], ok),
                      st(null, null), st([], { DnsStatus: "ServerUnreachable", Firewall: true, PhoneLinkAtHome: true, RemoteLoginAtHome: true, LastCheck: 1000 }),
                      st([], { DnsStatus: "ForcedPlaintext", Firewall: true, LastCheck: 1000 }), st([], { DnsStatus: "VpnDns", Firewall: true, LastCheck: 1000 })]
        for (var i = 0; i < states.length; i++) {
            verify(P.caption(states[i], i18n).length <= 22, P.caption(states[i], i18n))
            var rows = P.rows(states[i], i18n, i18np)
            for (var j = 0; j < rows.length; j++) {
                var n = rows[j].label.length + rows[j].text.length + (rows[j].kind === "use" ? 4 : 1)
                verify(n <= 29, rows[j].label + " " + rows[j].text + " " + n)   // 360 / (7 * 1.6)... see the tile test for pixels
            }
        }
    }
    function test_the_screen_reader_name_has_every_row_and_no_clock() {
        var n = P.accessibleName(st([cap("microphone", "VoxRec", "app")], ok), i18n, i18np)
        verify(n.indexOf("microphone: in use, named by the app: VoxRec") >= 0, n)
        verify(n.indexOf("encrypted dns: on") >= 0 && n.indexOf("firewall: on") >= 0, n)
        compare(P.accessibleName(st(null, null), i18n, i18np), "Privacy. camera: unknown. microphone: unknown. screen: unknown. encrypted dns: unknown. firewall: unknown")
    }
    function test_no_banned_or_score_words() {
        var all = JSON.stringify([P.rows(st([], ok), i18n, i18np), P.rows(st(null, null), i18n, i18np)])
        verify(!/secure|protected|100%|score|cannot be tracked|anonymous/i.test(all))
    }
}
