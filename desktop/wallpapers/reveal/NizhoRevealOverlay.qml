// The Ribbon opening on the first desktop after a start. Loaded by the dynamic wallpaper (see
// patch-reveal.py) in Plasma only.
import QtCore
import QtQuick
import org.kde.kirigami as Kirigami
import "wanted.js" as Wanted

Item {
    id: overlay

    property var wallpaperItem          // the WallpaperItem
    property Item view                  // what it is showing
    readonly property alias revealState: gate

    readonly property var config: wallpaperItem ? wallpaperItem.configuration : null

    // Written by "nizho-wallpaper prepare" before Plasma starts, taken by the first desktop that reads it.
    Settings {
        id: start
        location: StandardPaths.writableLocation(StandardPaths.RuntimeLocation) + "/nizho-start.ini"
    }

    Component.onCompleted: gate.pending = Wanted.firstDesktop(start)

    NizhoRevealState {
        id: gate
        total: loader.item && loader.item.total > 0 ? loader.item.total : Wanted.REVEAL_SECONDS
        allowed: Wanted.wanted(overlay.config, overlay.view, Kirigami.Units.longDuration,
                               GraphicsInfo.api === GraphicsInfo.Software)
        onPendingChanged: if (!pending) Wanted.opened()
    }

    Loader {
        id: loader
        anchors.fill: parent
        active: gate.armed
        sourceComponent: NizhoReveal {
            sourceItem: overlay.view
            style: overlay.config.NizhoRevealStyle === "wave" ? "wave" : "expand"
            emerald: Wanted.emerald(overlay.config.Image)
            time: gate.time
            onBrokenChanged: if (broken) gate.finish()
        }
    }

    FrameAnimation {
        running: gate.armed && !gate.playing
        onTriggered: gate.frame(frameTime)
    }
}
