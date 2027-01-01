// The lock screen's wait after five wrong passwords, as it is shown (desktop/lockscreen/NizhoWait.qml), and what the
// password field does with keys meanwhile (NizhoPassword.qml). The counting is in scripts/test-lock-wait.py.
import QtQuick
import QtTest
import "../../desktop/lockscreen"

Item {
    id: stage
    width: 288
    height: 200

    Component {
        id: make
        NizhoWait {
            id: wait
            property var said: []
            property int gone: 0
            onStarted: words => said = said.concat([words])
            onOver: words => said = said.concat([words])
            onLost: gone++
        }
    }
    Component {
        id: password
        NizhoPassword {
            property bool woken: false
            onWake: woken = true
            check: QtObject {
                property var given: []
                property string prompt: ""
                property string promptForSecret: ""
                function respond(password) { given = given.concat([password]); }
            }
        }
    }
    Component {
        id: label
        Text {
            width: 288
            wrapMode: Text.WordWrap
            horizontalAlignment: Text.AlignHCenter
        }
    }

    TestCase {
        name: "LockWait"
        when: windowShown

        function tick(n) { return "Too many tries. Try again in " + n + " second" + (n === 1 ? "" : "s") + "."; }
        function key(code, text, repeat) { return { key: code, text: text || "", isAutoRepeat: !!repeat }; }

        function test_counts_down_and_speaks_twice() {
            const w = createTemporaryObject(make, stage);
            verify(!w.waiting);
            for (const n of [30, 29, 28, 2, 1]) {
                verify(w.heard(tick(n)));
                compare(w.left, n);
                verify(w.waiting);
            }
            verify(w.heard("You can type your password again."));
            verify(!w.waiting);
            verify(w.heard("You can type your password again."));
            compare(w.said, ["Too many tries. Try again in 30 seconds.", "You can type your password again."]);
            compare(w.gone, 0);
        }

        function test_words_data() {
            return [
                { tag: "27 s", n: 27, line: "0:27", spoken: "27 seconds" },
                { tag: "5 s", n: 5, line: "0:05", spoken: "5 seconds" },
                { tag: "1 s", n: 1, line: "0:01", spoken: "1 second" },
                { tag: "1 min", n: 60, line: "1:00", spoken: "1 minute" },
                { tag: "2 min", n: 120, line: "2:00", spoken: "2 minutes" },
                { tag: "5 min", n: 300, line: "5:00", spoken: "5 minutes" },
                { tag: "in between", n: 252, line: "4:12", spoken: "4 minutes 12 seconds" },
            ];
        }
        function test_words(row) {
            const w = createTemporaryObject(make, stage);
            w.heard(tick(row.n));
            compare(w.line, "Too many tries. Try again in " + row.line + ".");
            compare(w.said, ["Too many tries. Try again in " + row.spoken + "."]);
        }

        function test_other_messages_are_shown_as_before() {
            const w = createTemporaryObject(make, stage);
            for (const m of ["", "Place your finger on the reader", "Too many tries.", tick(30) + " x", "x " + tick(30)])
                verify(!w.heard(m), m);
            verify(!w.waiting);
        }

        function test_the_question_ends_it_too() {
            const w = createTemporaryObject(make, stage);
            w.end();
            compare(w.said, []);
            w.heard(tick(3));
            w.end();
            verify(!w.waiting);
            compare(w.said.length, 2);
        }

        function test_a_check_that_died_does_not_leave_the_field_off() {
            const w = createTemporaryObject(make, stage);
            w.missing.interval = 60;
            w.heard(tick(30));
            wait(40);
            w.heard(tick(29));              // still there: the time begins anew
            wait(40);
            verify(w.waiting);
            tryCompare(w, "gone", 1);
            verify(!w.waiting);
            w.heard(tick(20));
            w.end();
            wait(80);
            compare(w.gone, 1);
        }

        function test_figures_of_one_width_only_for_this_line() {
            const w = createTemporaryObject(make, stage);
            w.heard(tick(111));
            const other = createTemporaryObject(label, stage, { text: "other" });
            const line = createTemporaryObject(label, stage);
            line.text = Qt.binding(() => w.line);
            w.steady(stage);
            compare(JSON.stringify(line.font.features), '{"tnum":1}');
            compare(JSON.stringify(other.font.features), "{}");
            w.heard(tick(110));
            compare(line.text, "Too many tries. Try again in 1:50.");
        }

        function test_nothing_is_taken_or_kept_while_it_waits() {
            const k = createTemporaryObject(password, stage);
            k.submit("early");
            compare(k.waiting, "early");    // as before: typed before the check was ready
            k.paused = true;
            k.forget();
            k.submit("early");
            compare(k.waiting, "");
            k.paused = false;
            k.check.promptForSecret = "Password: ";
            k.secretPrompt();
            wait(20);
            compare(k.check.given, []);
            k.submit("right");
            compare(k.check.given, ["right"]);
        }

        // Somebody types on while the wait ends: the rest of the password must not count as one more wrong one.
        function test_the_rest_of_a_password_typed_too_early_is_dropped() {
            const k = createTemporaryObject(password, stage);
            k.tooEarly(key(Qt.Key_A, "a"));
            for (const e of [key(Qt.Key_B, "b"), key(Qt.Key_C, "c"), key(Qt.Key_Return, "\r")]) {
                wait(k.early.interval / 2);
                verify(k.onlyWakes(e, "", true));
            }
            tryCompare(k.early, "running", false);
            verify(!k.onlyWakes(key(Qt.Key_A, "a"), "", true));
        }

        function test_a_key_held_since_the_wait_types_nothing() {
            const k = createTemporaryObject(password, stage);
            k.tooEarly(key(Qt.Key_Return, "\r"));
            k.tooEarly(key(Qt.Key_Return, "\r", true));
            tryCompare(k.early, "running", false);
            verify(k.onlyWakes(key(Qt.Key_Return, "\r", true), "", true));
            verify(!k.onlyWakes(key(Qt.Key_Return, "\r"), "", true));
            // Held on, it does not begin the time anew: another key would do nothing for as long.
            k.tooEarly(key(Qt.Key_Return, "\r", true));
            verify(!k.early.running);
        }
    }
}
