// Keeps a password that was typed before the check was ready, and hands it over when it is asked for.
// Waking the screen starts the check anew; until it asks, Plasma drops the password without a word
// (its own code for this waits for "pamTimeout", which kscreenlocker 6.8 does not have).
// It is held only while the password field is on screen, and given once, to a password question.
import QtQuick

QtObject {
    id: keeper

    required property var check         // kscreenlocker's "authenticator"
    property bool asked: false          // the check waits for an answer
    property bool checking: false       // an answer was given and is being checked
    property string waiting: ""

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
