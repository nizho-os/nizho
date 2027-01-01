// Keeps a password that was typed before the check was ready, and hands it over when it is asked for.
// Waking the screen starts the check anew; until it asks, Plasma drops the password without a word
// (its own code for this waits for "pamTimeout", which kscreenlocker 6.8 does not have).
// It is held only while the password field is on screen, and given once, to a password question.
//
// It also decides what a key does while only the clock shows (onlyWakes). The password field has the keyboard
// then too, though it is not on screen, and Plasma shows it for a typed character only when the pointer is
// over the screen. So Space became the first character of a password nobody could see (laptop, Plasma 6.8.4).
import QtQuick

QtObject {
    id: keeper

    required property var check         // kscreenlocker's "authenticator"
    property bool asked: false          // the check waits for an answer
    property bool checking: false       // an answer was given and is being checked
    property string waiting: ""
    property int wokeWith: 0            // the key that only woke the view, while it is held down
    property bool paused: false         // too many wrong passwords: nothing is taken until the wait is over

    // Somebody goes on typing while the wait ends. The rest of that password would be one more wrong one.
    property Timer early: Timer { interval: 800 }

    signal wake()                       // show the password field

    // A question is open. Stopping the check empties both texts, without a signal.
    function questionOpen() {
        return check.promptForSecret !== "" || check.prompt !== "";
    }

    // A screen that appears later finds a question that was asked before, and nobody asks it again.
    Component.onCompleted: asked = questionOpen()

    // The check asked for a password. It takes the answer only after this signal has returned.
    // An empty question means that another way to sign in was chosen: the password was not meant for that one.
    function secretPrompt() {
        asked = check.promptForSecret !== "";
        checking = false;
        if (!asked)
            waiting = "";
        else if (waiting !== "")
            Qt.callLater(give);
    }

    // It asked something that is shown as it is typed, such as a code. A kept password never answers that.
    function openPrompt() {
        if (check.prompt !== "") {
            waiting = "";
            checking = false;
            asked = true;
        }
    }

    function submit(password) {
        if (paused)
            return;
        if (asked && questionOpen()) {
            waiting = "";
            asked = false;
            checking = true;
            check.respond(password);
        } else if (!checking) {        // a second Enter during the check must not count as a second try
            waiting = password;        // an empty one is not kept: Enter also wakes the screen
        }
    }

    function give() {
        if (asked && waiting !== "")
            submit(waiting);
    }

    // A key is on its way to the password field: "typed" is what the field holds, "shown" whether it is on
    // screen. True means the key only wakes the view and the field must not get it.
    // While the field shows, nothing changes: every key goes to it, a space too.
    // While only the clock shows, every key but Escape shows the field. Enter and Tab do nothing more, so
    // Enter never starts a check from the clock. With an empty field, Space, the arrows, Shift and other keys
    // without a character do nothing more either. A character is typed as well, so a password can be typed
    // straight away. With something in the field (Plasma hides the view ten seconds after it appeared, also
    // in the middle of typing), Space and the editing keys go on working on it.
    // Escape is left alone: kscreenlocker turns the screen off, and Plasma hides and empties the field.
    function onlyWakes(event, typed, shown) {
        if (event.key === Qt.Key_Escape)
            return false;
        // The waking key is still held down: its repeats would type spaces, or check an empty password.
        if (event.isAutoRepeat && event.key === wokeWith)
            return true;
        if (early.running) {
            tooEarly(event);
            return true;
        }
        wokeWith = 0;
        if (shown !== false)            // not known (Plasma renamed it): the key goes to the field, as in Plasma
            return false;
        wake();
        const enter = event.key === Qt.Key_Return || event.key === Qt.Key_Enter
            || event.key === Qt.Key_Tab || event.key === Qt.Key_Backtab;
        if (!enter && (typed !== "" || event.text.trim() !== ""))
            return false;
        wokeWith = event.key;
        return true;
    }

    // A key during the wait. The field is off and did not get it.
    function tooEarly(event) {
        if (event.isAutoRepeat)
            return;
        wokeWith = event.key;
        early.restart();
    }

    // The computer goes to sleep. The question stays open and is not asked again, so only the password goes.
    function forget() {
        waiting = "";
    }

    // The field went away, and the check with it: nothing stays behind.
    function stopped() {
        asked = false;
        checking = false;
        waiting = "";
    }
}
