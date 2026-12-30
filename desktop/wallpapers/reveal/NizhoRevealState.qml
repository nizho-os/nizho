// When the Ribbon opens: once, on the first desktop after the computer started. Never after a lock or a
// sleep. It only decides about a picture: it cannot delay signing in.
//   first desktop          -> armed: the strands rest folded while the desktop is still loading
//   the picture on screen  -> seen: frames with the wallpaper's own picture are being shown
//   those frames smooth    -> plays once, then the overlay is gone
// It never opens late: a picture that takes too long, or a desktop that stays busy after the picture is
// there, ends without the opening. Anything unexpected ends in finish() too, which leaves the plain wallpaper:
// in one step, or, when the resting Ribbon was already on the screen, by fading it away.
import QtQuick

QtObject {
    id: state

    property bool allowed: false        // setting on, motion on, the Ribbon chosen, shader usable
    property bool pending: false        // this is the first desktop and it has not opened yet
    property bool shown: false          // the wallpaper has decoded its picture
    property real total: 1.0            // seconds
    property bool playing: false
    property real time: 0
    property int smooth: 0              // smooth frames in a row, with the picture, while resting
    property bool seen: false           // a frame with the picture has been on the screen
    property string outcome: ""         // how it ended: opened, busy, late, stopped, stalled, broken
    readonly property bool armed: pending && allowed
    property bool leaving: false        // given up with the resting Ribbon on screen: it fades to the plain picture
    property real cover: 1              // how much of the resting Ribbon is left while it does
    property int fade: 350              // ms; 0: in one step

    readonly property int smoothFrames: 20
    // From the first frame with the picture. On the 27 December laptop the opening began after the bar, the
    // dock and the sound were there, which is about four seconds: past three it is left out.
    property int longestRest: 3000
    // From the desktop's start to the first frame with the picture. On the 29 December laptop the person
    // had opened an app 15 seconds after the desktop was ready: a wallpaper that moves then is in the way.
    property int patience: 15000

    signal ended(string outcome)

    // One frame that reached the screen while resting, and the time since the one before. A busy desktop
    // shows them late; opening then would stutter. Frames before the picture is there do not count.
    function frame(seconds) {
        if (!armed || !shown || playing)
            return;
        seen = true;
        smooth = seconds > 0 && seconds < 0.045 ? smooth + 1 : 0;
        if (smooth >= smoothFrames)
            play();
    }

    function play() {
        if (!armed || !shown || playing)
            return;
        playing = true;
        run.restart();
        deadline.restart();
    }

    function finish(how) {
        const first = pending;
        // Only what the person has seen is faded: the resting Ribbon above its picture, still wanted here.
        const soft = first && allowed && seen && fade > 0 && how !== "opened" && how !== "broken";
        if (soft)
            leaving = true;             // before the rest: the overlay stays loaded
        run.stop();
        deadline.stop();
        playing = false;
        pending = false;
        if (soft) {
            leave.restart();
            left.restart();
        } else if (!leaving) {
            time = 0;
        }
        if (first) {
            outcome = how || "stopped";
            ended(outcome);
        }
    }

    // The fade is over, or the Ribbon is no longer wanted here: the overlay goes.
    function gone() {
        leave.stop();
        left.stop();
        leaving = false;
        cover = 1;
        time = 0;
    }

    onArmedChanged: if (!armed && playing) finish("stopped")
    onAllowedChanged: if (!allowed && leaving) gone()
    onShownChanged: {
        smooth = 0;
        if (!shown && !playing)
            seen = false;
    }

    property Timer rest: Timer {
        interval: state.longestRest
        running: state.armed && state.seen && !state.playing
        onTriggered: state.finish("busy")
    }

    property Timer giveUp: Timer {
        interval: state.patience
        running: state.pending && !state.seen && !state.playing
        onTriggered: state.finish("late")
    }

    property NumberAnimation run: NumberAnimation {
        target: state
        property: "time"
        from: 0
        to: state.total
        duration: Math.round(state.total * 1000)
        onFinished: state.finish("opened")
    }

    property NumberAnimation leave: NumberAnimation {
        target: state
        property: "cover"
        from: 1
        to: 0
        duration: state.fade
        onFinished: state.gone()
    }

    property Timer left: Timer {
        interval: state.fade + 500
        onTriggered: state.gone()
    }

    // If no frames are drawn and the animation never reports the end, the overlay still goes.
    property Timer deadline: Timer {
        interval: Math.round(state.total * 1000) + 500
        onTriggered: state.finish("stalled")
    }
}
