// The wait after five wrong passwords in a row, as the lock screen shows it.
// Only shown here: pam_nizho_lock_wait.so counts, and does not let the password be asked for before the time is over.
// While it waits it sends the time left once a second, and one line at the end. All screens get the same lines.
import QtQuick

QtObject {
    id: wait

    property int left: 0                            // seconds; 0 when there is no wait
    readonly property bool waiting: left > 0
    readonly property string line: "Too many tries. Try again in " + Math.floor(left / 60) + ":" + String(left % 60).padStart(2, "0") + "."

    signal started(string words)                    // the words are for a screen reader
    signal over(string words)
    signal lost()                                   // the check that waits is gone, without the line at the end

    // A message of the check. True: it was about the wait and is not shown as it is.
    function heard(message) {
        const time = /^Too many tries\. Try again in (\d+) seconds?\.$/.exec(message);
        if (time) {
            const first = !waiting;
            left = Number(time[1]);
            missing.restart();
            if (first)
                started("Too many tries. Try again in " + spoken(left) + ".");
            return true;
        }
        if (message !== "You can type your password again.")
            return false;
        end();
        return true;
    }

    // The wait is over. A question for the password says so too, should the line at the end be missing.
    function end() {
        missing.stop();
        if (!waiting)
            return;
        left = 0;
        over("You can type your password again.");
    }

    function spoken(seconds) {
        const count = (n, unit) => n + " " + unit + (n === 1 ? "" : "s");
        const parts = [];
        if (seconds >= 60)
            parts.push(count(Math.floor(seconds / 60), "minute"));
        if (seconds % 60)
            parts.push(count(seconds % 60, "second"));
        return parts.join(" ");
    }

    // Figures of one width, so that the centred line stays still while it counts. The label is Breeze's.
    function steady(item) {
        if (item.text === line && item.font !== undefined)
            item.font.features = { "tnum": 1 };
        else
            for (const child of item.children)
                steady(child);
    }

    // The field must not stay off when the check has died: then it is started again, and it knows the time left.
    property Timer missing: Timer {
        interval: 5000
        onTriggered: {
            wait.left = 0;
            wait.lost();
        }
    }
}
