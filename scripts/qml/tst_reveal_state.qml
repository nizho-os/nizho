// When the Ribbon opens (desktop/wallpapers/reveal/NizhoRevealState.qml, wanted.js): once, on the first
// desktop after a start, when the desktop is smooth, and it always ends with the plain wallpaper.
import QtQuick
import QtTest
import "../../desktop/wallpapers/reveal"
import "../../desktop/wallpapers/reveal/wanted.js" as Wanted

Item {
    Component {
        id: make
        NizhoRevealState { allowed: true; pending: true; total: 0.3 }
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
            frames(s, 100, 0.016);
            verify(!s.playing);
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

        function test_opens_anyway_after_the_longest_rest() {
            const s = fresh({ longestRest: 100 });
            tryCompare(s, "playing", true, 1000);
            tryCompare(s, "armed", false, 2000);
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
            s.allowed = true;
            verify(!s.armed);
        }

        function test_deadline_removes_the_overlay_if_the_animation_stalls() {
            const s = fresh({ total: 0.2 });
            s.play();
            s.run.pause();
            tryCompare(s, "armed", false, 2000);
        }

        function test_both_pictures_open_and_only_one_is_emerald_waves() {
            const ribbon = "file:///usr/share/wallpapers/Nizho-Ribbon/contents/images/dynamic.avif";
            const shown = image => Wanted.wanted({ NizhoReveal: true, FillMode: 2, Image: image }, { visible: true }, 200, false);
            verify(shown(ribbon));
            verify(shown(ribbon + "#emerald"));
            verify(!shown("file:///home/u/own.avif"));
            verify(!Wanted.emerald(ribbon));
            verify(Wanted.emerald(ribbon + "#emerald"));
            verify(Wanted.emerald("file:///usr/share/wallpapers/Nizho-Ribbon/contents/images/emerald-waves.avif"));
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
        }
    }
}
