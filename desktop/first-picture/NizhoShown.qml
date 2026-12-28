// Tells nizho-first-picture that the wallpaper is on the screen, so that it ends. Loaded by the two kinds of
// wallpaper it can show (see patch-shown.py), in Plasma only, and gone again after that.
import QtCore
import QtQuick

Item {
    id: shown

    property bool ready: false      // the wallpaper has its picture, or cannot show one and says so
    signal done()

    property int frames: 0

    Settings {
        id: note
        location: StandardPaths.writableLocation(StandardPaths.RuntimeLocation) + "/nizho-desktop-shown.ini"
    }

    // A few frames, so that the picture, or the Ribbon resting above it, has been drawn and not only read.
    FrameAnimation {
        running: shown.ready
        onTriggered: {
            if (++shown.frames < 4)
                return;
            stop();
            note.setValue("shown", true);
            note.sync();
            shown.done();
        }
    }
}
