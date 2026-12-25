// The lock screen keeps a password typed before the check is ready (desktop/lockscreen/NizhoPassword.qml).
import QtQuick
import QtTest
import "../../desktop/lockscreen"

Item {
    Component {
        id: make
        QtObject {
            id: rig
            property var given: []
            property bool ready: false      // as in kscreenlocker: an answer counts only after the signal returned
            property string prompt: ""
            property string promptForSecret: ""
            property NizhoPassword keeper: NizhoPassword { check: rig }

            function respond(password) {
                given = given.concat([ready ? password : "LOST"]);
                ready = false;
            }
            function ask() {
                promptForSecret = "Password: ";
                keeper.secretPrompt();
                ready = true;
            }
        }
    }

    TestCase {
        name: "LockPassword"

        function fresh() { return createTemporaryObject(make, this); }

        function test_typed_before_it_is_asked() {
            const r = fresh();
            r.keeper.submit("one");
            compare(r.given, []);
            r.ask();
            tryCompare(r, "given", ["one"]);
            compare(r.keeper.waiting, "");
            r.ask();                        // wrong password, asked again: not given twice
            wait(20);
            compare(r.given, ["one"]);
        }

        function test_asked_first() {
            const r = fresh();
            r.ask();
            r.keeper.submit("one");
            compare(r.given, ["one"]);
        }

        function test_the_last_one_counts() {
            const r = fresh();
            r.keeper.submit("one");
            r.keeper.submit("two");
            r.ask();
            tryCompare(r, "given", ["two"]);
        }

        function test_empty_is_only_an_answer_when_asked() {
            const r = fresh();
            r.keeper.submit("");
            r.ask();
            wait(20);
            compare(r.given, []);
            r.keeper.submit("");
            compare(r.given, [""]);
        }

        function test_nothing_stays_after_the_field_is_gone() {
            const r = fresh();
            r.keeper.submit("one");
            r.keeper.stopped();
            compare(r.keeper.waiting, "");
            r.ask();
            wait(20);
            compare(r.given, []);
        }

        function test_gone_between_question_and_answer() {
            const r = fresh();
            r.keeper.submit("one");
            r.ask();
            r.keeper.stopped();
            wait(20);
            compare(r.given, []);
        }

        function test_a_code_question_gets_no_kept_password() {
            const r = fresh();
            r.keeper.submit("one");
            r.prompt = "Code: ";
            r.keeper.openPrompt();
            r.ready = true;
            wait(20);
            compare(r.given, []);
            r.keeper.submit("123456");
            compare(r.given, ["123456"]);
        }

        function test_another_way_to_sign_in_was_chosen() {
            const r = fresh();
            r.ask();
            r.promptForSecret = "";
            r.keeper.secretPrompt();
            verify(!r.keeper.asked);
        }

        // From here on with a check that behaves like kscreenlocker 6.8.4: it does not ask again while a question is open.
        function locker(count) {
            const a = createTemporaryObject(likeKde, this);
            for (let i = 0; i < count; i++)
                addScreen(a);
            return a;
        }
        function addScreen(a) {
            const k = createTemporaryObject(screen, this, { check: a });
            a.screens = a.screens.concat([k]);
            return k;
        }
        function beat(a) {              // Plasma's timer
            for (let i = 0; i < 5; i++) {
                a.start();
                wait(10);
            }
        }

        function test_sleep_while_the_field_is_on_screen() {
            const a = locker(1), k = a.screens[0];
            a.start();
            k.submit("");
            a.fail();
            k.forget();
            k.submit("one");
            beat(a);
            compare(a.given, ["", "one"]);
        }

        function test_sleep_drops_a_kept_password() {
            const a = locker(1), k = a.screens[0];
            k.submit("one");
            k.forget();
            beat(a);
            compare(a.given, []);
        }

        function test_a_screen_that_appears_later() {
            const a = locker(1);
            a.start();
            addScreen(a).submit("one");
            beat(a);
            compare(a.given, ["one"]);
        }

        function test_the_other_screen_stopped_the_check() {
            const a = locker(2);
            a.start();
            a.screens[0].stopped();
            a.stop();
            a.screens[1].submit("one");
            beat(a);
            compare(a.given, ["one"]);
        }

        function test_a_second_enter_is_not_a_second_try() {
            const a = locker(1), k = a.screens[0];
            a.start();
            k.submit("wrong");
            k.submit("wrong");
            a.fail();
            wait(20);
            compare(a.given, ["wrong"]);
            k.submit("one");
            compare(a.given, ["wrong", "one"]);
        }

        function test_a_new_way_to_sign_in_gets_no_kept_password() {
            const a = locker(1), k = a.screens[0];
            k.submit("one");
            a.stop();
            k.openPrompt();
            k.secretPrompt();
            beat(a);
            compare(a.given, []);
        }
    }

    Component {
        id: screen
        NizhoPassword {}
    }

    Component {
        id: likeKde
        QtObject {
            property var given: []
            property bool running: false
            property bool open: false
            property string prompt: ""
            property string promptForSecret: ""
            property var screens: []

            function start() {
                if (running)
                    return;
                running = true;
                promptForSecret = "Password: ";
                for (const s of screens)
                    s.secretPrompt();
                open = true;
            }
            function stop() {
                promptForSecret = "";
                running = false;
                open = false;
            }
            function fail() {
                running = false;
                start();
            }
            function respond(password) {
                given = given.concat([open ? password : "LOST"]);
                open = false;
            }
        }
    }
}
