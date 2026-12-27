import QtQuick
import QtTest
import "../../desktop/plasma-dot-media/contents/ui/text.js" as M

TestCase {
    name: "DotMediaText"

    function i18n(s) {
        var args = Array.prototype.slice.call(arguments, 1)
        return s.replace(/%(\d)/g, function (m, n) { return args[n - 1] })
    }
    function player(o) {
        var p = { identity: "Elisa", status: "Playing", canPlay: true, canPause: true, canGoNext: true, canGoPrevious: true,
                  track: "Night Drive", artist: "The Midnight", length: 200000000, position: 100000000 }
        for (var k in o) p[k] = o[k]
        return p
    }

    function test_no_player_is_the_idle_rows_with_everything_disabled() {
        var v = M.view(null, i18n)
        compare(v.mode, "none")
        compare(v.title, "NOT PLAYING")
        compare(v.line2, "NO PLAYER FOUND")
        compare(v.lit, 0)
        verify(!v.playEnabled && !v.prevEnabled && !v.nextEnabled)
        compare(M.view(undefined, i18n).mode, "none")
    }
    function test_playing_shows_track_artist_progress_and_pause() {
        var v = M.view(player(), i18n)
        compare(v.mode, "playing")
        compare(v.title, "Night Drive")
        compare(v.line2, "The Midnight")
        compare(v.lit, 15)
        verify(v.showPause && v.playEnabled && v.prevEnabled && v.nextEnabled)
    }
    function test_a_shared_screen_names_nothing_and_keeps_the_buttons() {
        var whys = { shared: "SCREEN IS SHARED", off: "CAN'T CHECK SHARING", unread: "CAN'T CHECK SHARING" }
        for (var why in whys) {
            for (var status of ["Playing", "Paused"]) {
                var v = M.view(player({ hidden: why, status: status }), i18n)
                compare(v.title, "TITLE HIDDEN")
                compare(v.line2, whys[why])
                compare(v.who, "")
                compare(v.lit, 15)
                verify(v.playEnabled && v.prevEnabled && v.nextEnabled)
                verify(!/Night|Midnight|Elisa/.test(JSON.stringify(v) + M.accessibleName(v, i18n)))
            }
            verify(!/Elisa/.test(JSON.stringify(M.view(player({ hidden: why, status: "Stopped" }), i18n))))
        }
        compare(M.view(player({ hidden: "" }), i18n).title, "Night Drive")
    }
    function test_paused_says_paused_and_offers_play() {
        var v = M.view(player({ status: "Paused" }), i18n)
        compare(v.mode, "paused")
        compare(v.line2, "The Midnight \u00B7 PAUSED")
        verify(!v.showPause)
        verify(v.playEnabled)
    }
    function test_a_stopped_player_is_named_and_play_waits_for_can_play() {
        var v = M.view(player({ status: "Stopped", canPlay: true }), i18n)
        compare(v.mode, "stopped")
        compare(v.title, "NOT PLAYING")
        compare(v.line2, "Elisa \u00B7 STOPPED")
        compare(v.lit, 0)
        verify(v.playEnabled)
        verify(!v.prevEnabled && !v.nextEnabled)
        var no = M.view(player({ status: "Stopped", canPlay: false }), i18n)
        verify(!no.playEnabled)
        compare(M.view(player({ status: "Unknown", canPlay: false }), i18n).mode, "stopped")
    }
    function test_play_pause_is_gated_by_what_the_player_reports() {
        verify(!M.view(player({ canPause: false }), i18n).playEnabled)
        verify(!M.view(player({ status: "Paused", canPlay: false }), i18n).playEnabled)
        verify(!M.view(player({ canGoNext: false }), i18n).nextEnabled)
        verify(!M.view(player({ canGoPrevious: false }), i18n).prevEnabled)
    }
    function test_progress_is_rounded_down_clamped_and_zero_without_a_length() {
        compare(M.lit(0, 100), 0)
        compare(M.lit(99, 100), 29)
        compare(M.lit(100, 100), 30)
        compare(M.lit(500, 100), 30)
        compare(M.lit(-5, 100), 0)
        compare(M.lit(50, 0), 0)
        compare(M.lit(50, -1), 0)
        compare(M.lit(NaN, 100), 0)
        compare(M.lit(undefined, undefined), 0)
        compare(M.view(player({ length: 0 }), i18n).lit, 0)
    }
    function test_long_text_is_cut_to_the_width_and_the_paused_suffix_stays_whole() {
        var v = M.view(player({ track: "A very long track title that cannot fit", artist: "An equally long artist name here",
                                status: "Paused" }), i18n)
        verify(Array.from(v.title).length <= 21, v.title)
        verify(Array.from(v.line2).length <= 21, v.line2)
        verify(v.line2.indexOf("\u2026 \u00B7 PAUSED") > 0, v.line2)
        compare(M.fit("exactly twenty-one ch", 21), "exactly twenty-one ch")
    }
    function test_a_missing_track_or_artist_falls_back_to_the_player_name_never_a_guess() {
        var v = M.view(player({ track: "", artist: "" }), i18n)
        compare(v.title, "Elisa")
        compare(v.line2, "Elisa")
        var u = M.view(player({ track: "", artist: "", identity: "" }), i18n)
        compare(u.title, "UNKNOWN TRACK")
    }
    function test_player_text_is_cleaned_of_control_and_direction_characters() {
        var v = M.view(player({ track: "Song\u202E\u0007  one\n two", artist: "\u200Bx" }), i18n)
        compare(v.title, "Song one two")
        compare(v.line2, "x")
        compare(M.clean(null), "")
        compare(Array.from(M.clean(new Array(1000).join("a"))).length, 300)
    }
    function test_accessible_names() {
        compare(M.accessibleName(M.view(null, i18n), i18n), "Media, no player found")
        compare(M.accessibleName(M.view(player(), i18n), i18n), "Media, playing: Night Drive, The Midnight")
        compare(M.accessibleName(M.view(player({ status: "Paused" }), i18n), i18n), "Media, paused: Night Drive, The Midnight \u00B7 PAUSED")
        compare(M.accessibleName(M.view(player({ status: "Stopped" }), i18n), i18n), "Media, Elisa, not playing")
    }
    function test_banned_words_are_absent() {
        var s = JSON.stringify([M.view(null, i18n), M.view(player(), i18n)])
        verify(!/secure|protected|100%/i.test(s))
    }
}
