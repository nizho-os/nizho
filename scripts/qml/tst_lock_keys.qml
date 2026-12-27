// With only the clock on the lock screen, a key wakes the view before the hidden password field takes it
// (desktop/lockscreen/NizhoPassword.qml, onlyWakes). Real key events on a stand-in built like Plasma's
// LockScreenUi.qml and MainBlock.qml: the field keeps the keyboard while it is not visible.
import QtQuick
import QtTest
import "../../desktop/lockscreen"

Item {
    id: stage
    width: 400
    height: 200

    // The check: asks a moment after it is started, as kscreenlocker does.
    QtObject {
        id: locker
        property var given: []
        property bool running: false
        property bool open: false
        property string prompt: ""
        property string promptForSecret: ""
        property var screens: []
        property Timer ask: Timer {
            interval: 30
            onTriggered: {
                locker.promptForSecret = "Password: ";
                for (const s of locker.screens)
                    s.keeper.secretPrompt();
                locker.open = true;
            }
        }
        function startAuthenticating() {
            if (running)
                return;
            running = true;
            ask.restart();
        }
        function stopAuthenticating() {
            ask.stop();
            promptForSecret = "";
            running = false;
            open = false;
        }
        function respond(password) {
            given = given.concat([open ? password : "LOST"]);
            open = false;
        }
    }

    QtObject {
        id: sync                        // Plasma's PasswordSync: one text for every screen
        property string password
    }

    Component {
        id: screen
        MouseArea {                     // Plasma's lockScreenRoot
            id: area
            property bool uiVisible: false
            property alias field: field
            property alias keeper: keeper
            width: 200
            height: 200
            onUiVisibleChanged: {
                if (uiVisible) {
                    locker.startAuthenticating();
                } else {
                    keeper.stopped();
                    locker.stopAuthenticating();
                }
            }
            Keys.onEscapePressed: {
                if (uiVisible) {
                    uiVisible = false;
                    sync.password = "";
                }
            }
            Keys.onPressed: event => {
                uiVisible = true;
                event.accepted = false;
            }
            NizhoPassword {
                id: keeper
                check: locker
                onWake: area.uiVisible = true
            }
            FocusScope {                // Plasma's mainStack: not visible while only the clock shows
                anchors.fill: parent
                focus: true
                opacity: area.uiVisible ? 1 : 0
                visible: opacity > 0
                TextInput {
                    id: field
                    anchors.fill: parent
                    focus: true
                    echoMode: TextInput.Password
                    text: sync.password
                    onTextChanged: sync.password = text
                    onAccepted: if (area.uiVisible) keeper.submit(text)
                    Keys.onPressed: event => {
                        if (keeper.onlyWakes(event, text, area.uiVisible)) {
                            event.accepted = true;
                            return;
                        }
                        if ((event.key === Qt.Key_Left || event.key === Qt.Key_Right) && !text)
                            event.accepted = true;      // Plasma changes the account here
                    }
                }
            }
        }
    }

    TestCase {
        name: "LockKeys"
        when: windowShown

        property var area
        property var field

        function init() {
            locker.stopAuthenticating();
            locker.given = [];
            sync.password = "";
            area = createTemporaryObject(screen, stage);
            field = area.field;
            locker.screens = [area];
            field.forceActiveFocus();
            verify(field.activeFocus && !field.visible && !area.uiVisible);
        }

        function test_space_only_wakes() {
            keyClick(Qt.Key_Space);
            verify(area.uiVisible);
            compare(field.text, "");
            keyClick(Qt.Key_Space);     // the field shows: a space is a character
            compare(field.text, " ");
        }

        function test_a_letter_wakes_and_counts() {
            keyClick("a");
            verify(area.uiVisible);
            compare(field.text, "a");
        }

        function test_five_letters_in_50_ms_and_enter() {
            for (const c of "hello")
                keyClick(c, Qt.NoModifier, 10);
            keyClick(Qt.Key_Return);
            tryCompare(locker, "given", ["hello"]);
        }

        function test_enter_only_wakes_data() {
            return [{ tag: "return", key: Qt.Key_Return }, { tag: "enter", key: Qt.Key_Enter }];
        }
        function test_enter_only_wakes(data) {
            keyClick(data.key);
            verify(area.uiVisible);
            wait(100);
            compare(locker.given, []);
            compare(area.keeper.waiting, "");
        }

        function test_keys_that_type_nothing_only_wake_data() {
            return [
                { tag: "left", key: Qt.Key_Left }, { tag: "right", key: Qt.Key_Right },
                { tag: "up", key: Qt.Key_Up }, { tag: "down", key: Qt.Key_Down },
                { tag: "shift", key: Qt.Key_Shift }, { tag: "control", key: Qt.Key_Control },
                { tag: "tab", key: Qt.Key_Tab }, { tag: "backtab", key: Qt.Key_Backtab },
                { tag: "backspace", key: Qt.Key_Backspace }, { tag: "f5", key: Qt.Key_F5 },
            ];
        }
        function test_keys_that_type_nothing_only_wake(data) {
            keyClick(data.key);
            verify(area.uiVisible);
            compare(field.text, "");
            verify(field.activeFocus);
            wait(100);
            compare(locker.given, []);
            keyClick("a");
            compare(field.text, "a");
        }

        function test_escape_keeps_its_meaning() {
            keyClick(Qt.Key_Escape);
            verify(!area.uiVisible);
            keyClick("a");
            keyClick(Qt.Key_Escape);
            verify(!area.uiVisible);
            compare(field.text, "");
        }

        function test_a_space_inside_a_password_counts_when_the_view_hid_itself() {
            keyClick("a");
            area.uiVisible = false;     // Plasma's timer, ten seconds after the view appeared
            compare(field.text, "a");
            keyClick(Qt.Key_Space);
            verify(area.uiVisible);
            keyClick("b");
            keyClick(Qt.Key_Return);
            tryCompare(locker, "given", ["a b"]);
        }

        function test_a_second_screen() {
            const other = createTemporaryObject(screen, stage, { x: 200 });
            locker.screens = [area, other];
            keyClick("a");
            compare(other.field.text, "a");
            verify(!other.uiVisible);
            other.field.forceActiveFocus();
            keyClick(Qt.Key_Space);     // the password goes on, on the other screen
            verify(other.uiVisible);
            compare(field.text, "a ");
        }

        function test_after_suspend() {
            keyClick("a");
            area.keeper.forget();       // Plasma: before the computer sleeps
            sync.password = "";
            area.uiVisible = false;
            keyClick(Qt.Key_Space);
            verify(area.uiVisible);
            compare(field.text, "");
            for (const c of "hello")
                keyClick(c);
            keyClick(Qt.Key_Return);
            tryCompare(locker, "given", ["hello"]);
        }

        // A key held down: the ones that follow the waking key are not typed and start no locker.
        function held(key, text) {
            return { key: key, text: text, isAutoRepeat: true };
        }
        function test_a_held_space_types_nothing() {
            const k = area.keeper;
            verify(k.onlyWakes({ key: Qt.Key_Space, text: " ", isAutoRepeat: false }, "", false));
            verify(k.onlyWakes(held(Qt.Key_Space, " "), "", true));
            verify(k.onlyWakes(held(Qt.Key_Space, " "), "", true));
            verify(!k.onlyWakes({ key: Qt.Key_Space, text: " ", isAutoRepeat: false }, "", true));   // pressed anew
            verify(!k.onlyWakes(held(Qt.Key_Space, " "), " ", true));
        }
        function test_a_held_enter_starts_no_check() {
            const k = area.keeper;
            verify(k.onlyWakes({ key: Qt.Key_Return, text: "\r", isAutoRepeat: false }, "", false));
            verify(k.onlyWakes(held(Qt.Key_Return, "\r"), "", true));
            verify(!k.onlyWakes({ key: Qt.Key_Return, text: "\r", isAutoRepeat: false }, "", true));
        }
        function test_a_held_letter_is_typed_as_always() {
            const k = area.keeper;
            verify(!k.onlyWakes({ key: Qt.Key_A, text: "a", isAutoRepeat: false }, "", false));
            verify(!k.onlyWakes(held(Qt.Key_A, "a"), "a", true));
        }
        // Plasma may rename what says whether the field shows: then every key goes to the field, as in Plasma.
        function test_nothing_changes_when_it_is_not_known_whether_the_field_shows() {
            const k = area.keeper;
            let woke = 0;
            k.wake.connect(() => woke++);
            for (const e of [[Qt.Key_Space, " "], [Qt.Key_Return, "\r"], [Qt.Key_Left, ""], [Qt.Key_A, "a"], [Qt.Key_Escape, ""]])
                verify(!k.onlyWakes({ key: e[0], text: e[1], isAutoRepeat: false }, "", undefined));
            compare(woke, 0);
        }
        function test_nothing_changes_while_the_field_shows() {
            const k = area.keeper;
            let woke = 0;
            k.wake.connect(() => woke++);
            for (const e of [[Qt.Key_Space, " "], [Qt.Key_Return, "\r"], [Qt.Key_Left, ""], [Qt.Key_Shift, ""], [Qt.Key_A, "a"], [Qt.Key_Escape, ""]])
                verify(!k.onlyWakes({ key: e[0], text: e[1], isAutoRepeat: false }, "", true));
            compare(woke, 0);
        }
    }
}
