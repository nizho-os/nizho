// What a Nizho top bar does with a choice about hiding (desktop/plasma-statuspill, BarChoice.js).
import QtQuick
import QtTest
import "../../desktop/plasma-statuspill/contents/ui/BarChoice.js" as B

TestCase {
    name: "BarChoice"
    property double now: 1700000001000
    function ask(names, mode, seen, screen) {
        return B.decide(names, screen || "DP-1", seen || { all: "", screen: "", was: 0 }, mode, now)
    }
    function test_no_file_changes_nothing() {
        compare(ask([], 2).mode, -1)
        compare(ask([], 0).mode, -1)
    }
    function test_a_new_choice_is_applied_once() {
        var r = ask(["all-1700000000100-hidden"], 0)
        compare(r.mode, 2)
        compare(r.seen.all, "1700000000100")
        // the person changed it in Plasma's panel settings since: the same file says nothing any more
        compare(ask(["all-1700000000100-hidden"], 1, r.seen).mode, -1)
        compare(ask(["all-1700000000100-hidden"], 0, r.seen).mode, -1)
        compare(ask(["all-1700000000101-shown"], 2, r.seen).mode, 0)
    }
    function test_the_newest_of_two_files_counts() {
        compare(ask(["all-1700000000100-hidden", "all-1700000000090-shown"], 0).mode, 2)
        compare(ask(["all-1700000000099-hidden", "all-1700000000100-shown"], 2).mode, 0)
    }
    function test_a_bar_already_as_asked_is_left_alone_and_the_file_is_noted() {
        var r = ask(["all-1700000000100-hidden"], 2)
        compare(r.mode, -1)
        compare(r.seen.all, "1700000000100")
    }
    function test_show_top_bar_and_back_is_for_one_screen() {
        var r = ask(["screen-1700000000200-shown-DP-1"], 1)
        compare(r.mode, 0)
        compare(r.seen.was, 1)
        compare(ask(["screen-1700000000200-shown-DP-1"], 1, undefined, "HDMI-A-1").mode, -1)
        var back = ask(["screen-1700000000201-back-DP-1"], 0, r.seen)
        compare(back.mode, 1)
    }
    function test_back_without_a_memory_hides_while_a_window_fills_the_screen() {
        compare(ask(["screen-1700000000201-back-DP-1"], 0).mode, 2)
    }
    function test_a_choice_in_settings_is_newer_than_an_old_button() {
        var r = ask(["screen-1700000000200-shown-DP-1", "all-1700000000300-hidden"], 0)
        compare(r.mode, 2)
        compare(ask(["screen-1700000000200-shown-DP-1", "all-1700000000300-hidden"], 2, r.seen).mode, -1)
    }
    function test_a_clock_that_was_ahead_and_is_set_back_does_not_block_a_choice() {
        // chosen with the clock five and a half hours ahead, noted by the bar; the clock is right again
        var seen = { all: String(now + 19800000), screen: String(now + 19800000), was: 0 }
        // the writers number a new choice above every one in the folder
        compare(ask(["all-" + (now + 19800001) + "-shown"], 2, seen).mode, 0)
        // a number from more than a day ahead counts as none, noted or in the folder
        var far = String(now + 86400001)
        compare(ask(["all-" + now + "-shown"], 2, { all: far, screen: far, was: 0 }).mode, 0)
        compare(ask(["screen-" + now + "-shown-DP-1"], 2, { all: far, screen: far, was: 0 }).mode, 0)
        compare(ask(["all-" + far + "-hidden", "all-" + now + "-shown"], 2).mode, 0)
        compare(ask(["all-9999999999999-hidden"], 0).mode, -1)
        compare(ask(["all-99999999999990-hidden", "all-100-hidden"], 0).mode, -1)
    }
    function test_other_names_are_ignored() {
        compare(ask(["all-x-hidden", "all-1700000000005-gone", "screen-1700000000005-shown-", "note.txt"], 0).mode, -1)
    }
    // "Hidden" is our own rule: the bar goes only while a window fills its screen.
    function test_only_a_window_that_fills_the_screen_counts() {
        compare(B.fills([]), false)
        compare(B.fills([{ max: false, full: false, min: false }]), false)   // snapped to a half, or small at the top
        compare(B.fills([{ max: true, full: false, min: false }]), true)
        compare(B.fills([{ max: false, full: true, min: false }]), true)
        compare(B.fills([{ max: true, full: false, min: true }]), false)     // minimised
        compare(B.fills([{ max: false, full: false, min: false }, { max: true, full: false, min: false }]), true)
    }
    function test_the_rule_sets_the_bar() {
        compare(B.held(true), 2)
        compare(B.held(false), 0)
        // what a bar under the rule is said to be, shown at the moment or not
        compare(B.said(true, 0), 2)
        compare(B.said(true, 2), 2)
        compare(B.said(false, 0), 0)
        compare(B.said(false, 1), 1)
    }
    function test_the_rule_ends_when_plasma_changes_the_bar() {
        compare(B.ours(true, 2, true), true)
        compare(B.ours(true, 0, false), true)
        compare(B.ours(true, 1, false), false)   // auto hide chosen in Plasma's panel settings
        compare(B.ours(true, 3, true), false)
        compare(B.ours(true, 0, true), false)    // always shown chosen there while a window fills the screen
        compare(B.ours(false, 2, true), false)
        compare(B.ours(true, -1, false), true)   // between two screens the bar has no panel: that is no change
        compare(B.ours(true, -1, true), true)
    }
    function test_screen_names_are_made_safe() {
        compare(B.safe("DP-1"), "DP-1")
        compare(B.safe("a b;$(x)/.."), "a_b___x__..")
    }
    function test_words() {
        compare([0, 1, 2, 3].map(B.word), ["none", "autohide", "dodgewindows", "windowsgobelow"])
    }
}
