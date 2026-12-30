// When the Ribbon opens (desktop/wallpapers/reveal/NizhoRevealState.qml, wanted.js): once, on the first
// desktop after a start, when its picture is on screen and the desktop is smooth, never late, and it always
// ends with the plain wallpaper.
import QtQuick
import QtTest
import "../../desktop/wallpapers/reveal"
import "../../desktop/wallpapers/reveal/wanted.js" as Wanted

Item {
    Component {
        id: make
        NizhoRevealState { allowed: true; pending: true; shown: true; total: 0.3 }
    }

    TestCase {
        name: "RevealState"
        when: windowShown

        function fresh(props) {
            return createTemporaryObject(make, this, props || {});
        }

        function frames(s, n, seconds) {
            for (let i = 0; i < n; i++)
                s.frame(seconds);
        }

        function test_rests_then_plays_once() {
            const s = fresh();
            verify(s.armed);
            verify(!s.playing);
            compare(s.time, 0);
            frames(s, s.smoothFrames, 0.016);
            verify(s.playing);
            tryCompare(s, "armed", false, 2000);
            verify(!s.playing);
            compare(s.time, 0);
            compare(s.outcome, "opened");
            frames(s, 100, 0.016);
            verify(!s.playing);
        }

        // 29 December, a laptop started from a slow stick: the wallpaper was on screen with nothing in it
        // for seconds, and the Ribbon opened and ended in that time.
        function test_frames_before_the_picture_do_not_count() {
            const s = fresh({ shown: false, longestRest: 100 });
            frames(s, 100, 0.016);
            wait(300);                              // the rest's limit has not begun either
            verify(s.armed);
            verify(!s.playing);
            verify(!s.seen);
            s.play();
            verify(!s.playing);
            s.shown = true;
            frames(s, s.smoothFrames - 1, 0.016);
            verify(!s.playing);
            s.frame(0.016);
            verify(s.playing);
        }

        function test_a_picture_that_comes_too_late_does_not_open() {
            const s = fresh({ shown: false, patience: 50 });
            tryCompare(s, "pending", false, 1000);
            compare(s.outcome, "late");
            s.shown = true;
            frames(s, 100, 0.016);
            verify(!s.playing);
        }

        function test_the_picture_is_on_time_until_its_first_frame() {
            const s = fresh({ shown: false, patience: 300 });
            wait(150);
            s.shown = true;
            s.frame(0);                             // seen: from here only the rest's limit counts
            wait(300);
            verify(s.pending);
            frames(s, s.smoothFrames, 0.016);
            verify(s.playing);
        }

        function test_the_picture_goes_again_before_it_opened() {
            const s = fresh();
            frames(s, s.smoothFrames - 1, 0.016);
            s.shown = false;
            verify(!s.seen);
            s.shown = true;
            s.frame(0.016);
            verify(!s.playing);                     // counted from the start again
        }

        function test_waits_while_the_desktop_is_busy() {
            const s = fresh();
            for (let i = 0; i < 10; i++) {
                frames(s, s.smoothFrames - 1, 0.016);
                s.frame(0.4);
            }
            verify(s.armed);
            verify(!s.playing);
        }

        function test_a_desktop_that_stays_busy_does_not_open_late() {
            const s = fresh({ longestRest: 100 });
            let played = false, said = [];
            s.playingChanged.connect(() => played = played || s.playing);
            s.ended.connect(how => said.push(how));
            s.frame(0.4);
            tryCompare(s, "pending", false, 1000);
            verify(!played);
            compare(s.outcome, "busy");
            frames(s, 100, 0.016);
            verify(!s.playing);
            s.finish("again");
            compare(said, ["busy"]);                // said once
        }

        // Given up with the resting Ribbon on the screen: it fades to the plain picture, it does not jump.
        function test_given_up_after_it_was_seen_fades() {
            const s = fresh({ longestRest: 100, fade: 300 });
            s.frame(0.4);
            tryCompare(s, "pending", false, 1000);
            verify(s.leaving);
            verify(!s.armed);
            tryVerify(() => s.cover > 0 && s.cover < 1, 1000);
            verify(s.leaving);
            tryCompare(s, "leaving", false, 2000);
            compare(s.cover, 1);
            compare(s.outcome, "busy");
            frames(s, 100, 0.016);
            verify(!s.playing && !s.leaving);
        }

        function test_one_step_when_it_was_never_seen_or_nothing_may_move() {
            const late = fresh({ shown: false, patience: 50 });
            tryCompare(late, "pending", false, 1000);
            verify(!late.leaving);
            const still = fresh({ longestRest: 50, fade: 0 });
            still.frame(0.4);
            tryCompare(still, "pending", false, 1000);
            verify(!still.leaving);
            const broken = fresh();
            broken.frame(0.4);
            broken.finish("broken");
            verify(!broken.leaving);
            const off = fresh({ longestRest: 50, fade: 2000 });   // animations switched off while it fades
            off.frame(0.4);
            tryCompare(off, "leaving", true, 1000);
            off.allowed = false;
            verify(!off.leaving);
            compare(off.cover, 1);
        }

        function test_a_stalled_opening_fades_from_where_it_stood() {
            const s = fresh({ total: 0.4, fade: 300 });
            frames(s, s.smoothFrames, 0.016);
            tryVerify(() => s.time > 0.05, 1000);
            s.run.pause();
            const stood = s.time;
            tryCompare(s, "leaving", true, 2000);
            compare(s.time, stood);
            compare(s.outcome, "stalled");
            tryCompare(s, "leaving", false, 2000);
            compare(s.time, 0);
        }

        function test_cut_off_follows_the_length() {
            const s = fresh({ total: Wanted.REVEAL_SECONDS });
            compare(s.run.duration, Math.round(Wanted.REVEAL_SECONDS * 1000));
            compare(s.deadline.interval, Math.round(Wanted.REVEAL_SECONDS * 1000) + 500);
            s.play();
            wait(Wanted.REVEAL_SECONDS * 1000 - 400);   // still opening: not cut off early
            verify(s.playing);
            tryCompare(s, "armed", false, 1500);
        }

        function test_not_the_first_desktop() {   // signed in again, Plasma restarted
            const s = fresh({ pending: false });
            frames(s, 100, 0.016);
            s.play();
            verify(!s.armed);
            verify(!s.playing);
        }

        function test_not_allowed() {   // setting off, reduced motion, another wallpaper
            const s = fresh({ allowed: false });
            frames(s, 100, 0.016);
            s.play();
            verify(!s.playing);
        }

        function test_the_picture_may_load_late() {
            const s = fresh({ allowed: false });
            wait(50);
            s.allowed = true;
            verify(s.armed);
            frames(s, s.smoothFrames, 0.016);
            verify(s.playing);
        }

        function test_choosing_the_ribbon_later_does_not_play() {
            const s = fresh({ allowed: false, patience: 50 });
            tryCompare(s, "pending", false, 1000);
            s.allowed = true;
            verify(!s.armed);
        }

        function test_switched_off_midway() {
            const s = fresh({ total: 2 });
            s.play();
            tryVerify(() => s.time > 0.05, 1000);
            s.allowed = false;
            verify(!s.playing);
            compare(s.time, 0);
            compare(s.outcome, "stopped");
            s.allowed = true;
            verify(!s.armed);
        }

        function test_deadline_removes_the_overlay_if_the_animation_stalls() {
            const s = fresh({ total: 0.2 });
            s.play();
            s.run.pause();
            tryCompare(s, "armed", false, 2000);
            compare(s.outcome, "stalled");
        }

        function test_both_pictures_open() {
            const ribbon = "file:///usr/share/wallpapers/Nizho-Ribbon/contents/images/dynamic.avif";
            const shown = image => Wanted.wanted({ NizhoReveal: true, FillMode: 2, Image: image }, { visible: true }, 200, false);
            verify(shown(ribbon));
            verify(shown(ribbon + "#emerald"));
            verify(!shown("file:///home/u/own.avif"));
        }

        function test_the_picture_is_there_when_it_is_decoded() {
            compare(Image.Ready, 1);
            const view = status => ({ visible: true, status: status });
            verify(Wanted.loaded(view(Image.Ready)));
            verify(!Wanted.loaded(view(Image.Loading)));
            verify(!Wanted.loaded(view(Image.Null)));
            verify(!Wanted.loaded(view(Image.Error)));
            verify(!Wanted.loaded({ visible: false, status: Image.Ready }));
            verify(!Wanted.loaded(null));
            verify(Wanted.loaded({ visible: true }));
        }

        function test_the_journal_line_says_why_and_names_no_picture() {
            const own = { NizhoReveal: true, FillMode: 2, Image: "file:///home/somebody/own.avif" };
            const ribbon = { NizhoReveal: true, FillMode: 2, Image: "file:///usr/share/wallpapers/Nizho-Ribbon/contents/images/dynamic.avif" };
            compare(Wanted.missing(own, { visible: true }, 200, false), "another wallpaper");
            compare(Wanted.missing(ribbon, { visible: true, status: Image.Loading }, 200, false), "the picture is not decoded");
            compare(Wanted.missing(ribbon, { visible: true, status: Image.Ready }, 200, false), "");
            for (const cfg of [null, own, ribbon, { NizhoReveal: false, FillMode: 2, Image: own.Image }]) {
                for (const args of [[{ visible: false }, 200, false], [{ visible: true }, 0, false], [{ visible: true }, 200, true]]) {
                    const lacks = Wanted.missing(cfg, args[0], args[1], args[2]);
                    verify(lacks !== "");
                    compare(Wanted.wanted(cfg, args[0], args[1], args[2]), false);
                    verify(Wanted.line("late", lacks, -1, 15000).indexOf("somebody") < 0);
                }
            }
            compare(Wanted.line("opened", "", 5210, 8190), "nizho-reveal: opened; picture after 5210 ms, ended after 8190 ms");
            compare(Wanted.line("late", "the picture is not decoded", -1, 15003),
                    "nizho-reveal: not opened: no picture on screen in time (the picture is not decoded); picture never, ended after 15003 ms");
            compare(Wanted.line("no note", "", 0, 0), "nizho-reveal: not opened: the start left no note (nizho-start.ini)");
            for (const how of ["opened", "busy", "late", "stopped", "stalled", "broken", "not first", "no note"])
                verify(Wanted.line(how, "", 1, 2).indexOf("nizho-reveal: ") === 0 && Wanted.line(how, "", 1, 2).indexOf("undefined") < 0);
        }

        function test_the_note_is_taken_once() {
            const note = {
                play: "true", writes: 0,
                value: function (key, other) { return this.play; },
                setValue: function (key, to) { this.play = to; this.writes++; },
                sync: function () {}
            };
            Wanted.first = null;
            verify(Wanted.firstDesktop(note));
            verify(Wanted.firstDesktop(note));      // the second screen opens too
            compare(note.writes, 1);
            Wanted.opened();
            verify(!Wanted.firstDesktop(note));     // a screen connected later does not
            Wanted.first = null;                    // Plasma started again
            verify(!Wanted.firstDesktop(note));
            compare(Wanted.note, "not first");
            Wanted.first = null;                    // the start wrote no note
            verify(!Wanted.firstDesktop({ value: function (key) { return undefined; } }));
            compare(Wanted.note, "no note");
        }
    }
}
