// The Ribbon opening on the first desktop after a start. Loaded by the dynamic wallpaper (see
// patch-reveal.py) in Plasma only.
import QtCore
import QtQuick
import QtQuick.Window
import org.kde.kirigami as Kirigami
import "wanted.js" as Wanted

Item {
    id: overlay

    property var wallpaperItem          // the WallpaperItem
    property Item view                  // what it is showing
    property bool software: GraphicsInfo.api === GraphicsInfo.Software
    readonly property alias revealState: gate
    readonly property alias resting: loader

    readonly property var config: wallpaperItem ? wallpaperItem.configuration : null

    property double began: 0            // ms: when this desktop began, the first frame with the picture, the last frame
    property double pictureAt: 0
    property double lastFrame: 0

    // Written by "nizho-wallpaper prepare" before Plasma starts, taken by the first desktop that reads it.
    Settings {
        id: start
        location: StandardPaths.writableLocation(StandardPaths.RuntimeLocation) + "/nizho-start.ini"
    }

    Component.onCompleted: {
        began = Date.now();
        const asked = Wanted.first === null;
        gate.pending = Wanted.firstDesktop(start);
        if (asked && !gate.pending)
            console.info(Wanted.line(Wanted.note, "", 0, 0));
    }

    NizhoRevealState {
        id: gate
        total: loader.item && loader.item.total > 0 ? loader.item.total : Wanted.REVEAL_SECONDS
        allowed: Wanted.wanted(overlay.config, overlay.view, Kirigami.Units.longDuration, overlay.software)
        shown: Wanted.loaded(overlay.view)
        onSeenChanged: if (seen && overlay.pictureAt === 0) overlay.pictureAt = Date.now()
        // One line for the journal: whether the Ribbon opened and, if not, why. Times only.
        onEnded: outcome => {
            Wanted.opened();
            console.info(Wanted.line(outcome, Wanted.missing(overlay.config, overlay.view, Kirigami.Units.longDuration, overlay.software),
                                     overlay.pictureAt > 0 ? overlay.pictureAt - overlay.began : -1, Date.now() - overlay.began));
        }
    }

    Loader {
        id: loader
        anchors.fill: parent
        active: gate.armed || gate.leaving
        // Given up after the resting Ribbon was shown: it fades to the plain picture under it. As a layer,
        // because the shader's item is drawn without blending.
        opacity: gate.cover
        layer.enabled: gate.leaving
        sourceComponent: NizhoReveal {
            sourceItem: overlay.view
            style: overlay.config.NizhoRevealStyle === "wave" ? "wave" : "expand"
            time: gate.time
            onBrokenChanged: if (broken) gate.finish("broken")
        }
    }

    // While it rests nothing on the desktop changes, so nothing would be drawn: ask for frames, and count
    // the ones that the screen was given. A window that is not shown gets none.
    FrameAnimation {
        running: gate.armed && !gate.playing
        onTriggered: if (overlay.Window.window) overlay.Window.window.update()
    }

    Connections {
        target: overlay.Window.window
        enabled: gate.armed && !gate.playing
        function onFrameSwapped() {
            const now = Date.now();
            gate.frame(overlay.lastFrame > 0 ? (now - overlay.lastFrame) / 1000 : 0);
            overlay.lastFrame = now;
        }
    }
}
