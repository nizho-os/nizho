// When the Ribbon opens: once, on the first desktop after the computer started. Never after a lock or a
// sleep. It only decides about a picture: it cannot delay signing in.
//   first desktop     -> armed: the strands rest folded while the desktop is still loading
//   desktop is smooth -> plays once, then the overlay is gone
// Anything unexpected ends in finish(), which leaves the plain wallpaper on screen.
import QtQuick

QtObject {
    id: state

    property bool allowed: false        // setting on, motion on, the Ribbon on screen, shader usable
    property bool pending: false        // this is the first desktop and it has not opened yet
    property real total: 1.0            // seconds
    property bool playing: false
    property real time: 0
    property int smooth: 0              // smooth frames in a row while resting
    readonly property bool armed: pending && allowed

    readonly property int smoothFrames: 20
    property int longestRest: 6000      // open anyway after this, in ms
    property int patience: 30000        // no Ribbon on screen until then: this start has none

    // One drawn frame while resting. A busy desktop draws late; opening then would stutter.
    function frame(seconds) {
        if (!armed || playing)
            return;
        smooth = seconds > 0 && seconds < 0.045 ? smooth + 1 : 0;
        if (smooth >= smoothFrames)
            play();
    }

    function play() {
        if (!armed || playing)
            return;
        playing = true;
        run.restart();
        deadline.restart();
    }

    function finish() {
        pending = false;
        run.stop();
        deadline.stop();
        playing = false;
        time = 0;
    }

    onArmedChanged: if (!armed && playing) finish()

    property Timer rest: Timer {
        interval: state.longestRest
        running: state.armed && !state.playing
        onTriggered: state.play()
    }

    property Timer giveUp: Timer {
        interval: state.patience
        running: state.pending && !state.playing
        onTriggered: state.finish()
    }

    property NumberAnimation run: NumberAnimation {
        target: state
        property: "time"
        from: 0
        to: state.total
        duration: Math.round(state.total * 1000)
        onFinished: state.finish()
    }

    // If no frames are drawn and the animation never reports the end, the overlay still goes.
    property Timer deadline: Timer {
        interval: Math.round(state.total * 1000) + 500
        onTriggered: state.finish()
    }
}
