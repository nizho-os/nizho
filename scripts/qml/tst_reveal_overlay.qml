// The Ribbon's opening inside a window (desktop/wallpapers/reveal/NizhoRevealOverlay.qml): it waits for the
// wallpaper's decoded picture and for frames that the window really shows, and takes the start's note once.
import QtCore
import QtQuick
import QtQuick.Window
import QtTest
import "../../desktop/wallpapers/reveal"
import "../../desktop/wallpapers/reveal/wanted.js" as Wanted

Item {
    id: top
    width: 320; height: 180

    Settings {
        id: note
        location: StandardPaths.writableLocation(StandardPaths.RuntimeLocation) + "/nizho-start.ini"
    }

    // As the dynamic wallpaper: its view is visible once the file is known, and holds a picture only later.
    Component {
        id: desktop
        Item {
            id: desk
            anchors.fill: parent
            property alias view: view
            property alias overlay: overlay
            property var configuration: ({ NizhoReveal: true, FillMode: 2, NizhoRevealStyle: "expand",
                                           Image: "file:///usr/share/wallpapers/Nizho-Ribbon/contents/images/dynamic.avif" })
            Item {
                id: view
                anchors.fill: parent
                property int status: Image.Loading
                Rectangle { anchors.fill: parent; color: "#1d6b4f"; visible: view.status === Image.Ready }
            }
            NizhoRevealOverlay {
                id: overlay
                anchors.fill: parent
                wallpaperItem: desk
                view: view
                software: false         // the tests run without a graphics card; the gate is what they are about
            }
        }
    }

    Window {
        id: other
        width: 320; height: 180
        visible: false
    }

    TestCase {
        name: "RevealOverlay"
        when: windowShown

        function firstDesktop(parent) {
            note.setValue("play", "true");
            note.sync();
            Wanted.first = null;
            const d = createTemporaryObject(desktop, parent);
            verify(d.overlay.revealState.armed);
            return d;
        }

        function watch(gate) {
            const seen = { played: false };
            gate.playingChanged.connect(() => seen.played = seen.played || gate.playing);
            return seen;
        }

        function test_waits_for_the_picture() {
            const d = firstDesktop(top), gate = d.overlay.revealState, seen = watch(gate);
            wait(1200);                             // old: began after 0.3 s, over a picture that was not there
            verify(!seen.played);
            verify(!gate.seen);
            verify(gate.pending);
            d.view.status = Image.Ready;
            tryCompare(gate, "playing", true, 2000);
            verify(gate.seen);
            tryCompare(gate, "outcome", "opened", 5000);
            note.sync();
            compare(String(note.value("play")), "false");
        }

        function test_waits_for_frames_on_the_screen() {
            const d = firstDesktop(other.contentItem), gate = d.overlay.revealState, seen = watch(gate);
            d.view.status = Image.Ready;
            wait(1200);                             // decoded, but the window shows nothing
            verify(!seen.played);
            verify(!gate.seen);
            other.visible = true;
            tryCompare(gate, "playing", true, 3000);
            tryCompare(gate, "outcome", "opened", 5000);
            other.visible = false;
        }

        function test_no_picture_in_time() {
            const d = firstDesktop(top), gate = d.overlay.revealState, seen = watch(gate);
            gate.patience = 300;
            tryCompare(gate, "outcome", "late", 2000);
            verify(!gate.leaving);                  // never seen: in one step
            verify(!d.overlay.resting.active);
            d.view.status = Image.Ready;
            wait(600);
            verify(!seen.played);
        }

        // The picture is there, but the desktop cannot show frames evenly: no opening, and none later.
        function test_a_busy_desktop() {
            const d = firstDesktop(top), gate = d.overlay.revealState, seen = watch(gate);
            gate.longestRest = 700;
            d.view.status = Image.Ready;
            const until = Date.now() + 1500;
            while (Date.now() < until && gate.pending) {
                wait(100);                          // a few frames, fewer than it wants in a row
                const stop = Date.now() + 120;
                while (Date.now() < stop) {}        // the desktop's own thread is held
            }
            compare(gate.outcome, "busy");
            verify(gate.seen);
            // The resting Ribbon was on the screen: it fades away, it is not taken off in one step.
            verify(gate.leaving);
            verify(d.overlay.resting.active);
            verify(d.overlay.resting.layer.enabled);
            tryVerify(() => d.overlay.resting.opacity > 0 && d.overlay.resting.opacity < 1, 1000);
            tryCompare(d.overlay.resting, "active", false, 2000);
            compare(d.overlay.resting.opacity, 1);
            verify(!seen.played);
        }

        function test_not_the_first_desktop() {
            note.setValue("play", "false");
            note.sync();
            Wanted.first = null;
            const d = createTemporaryObject(desktop, top), gate = d.overlay.revealState, seen = watch(gate);
            d.view.status = Image.Ready;
            wait(600);
            verify(!gate.armed);
            verify(!seen.played);
            compare(Wanted.note, "not first");
        }
    }
}
