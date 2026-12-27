// Dot media: a 2 x 1 tile for the media player that is playing, from the system's MPRIS list (the same source Plasma's
// own media controls use). While the screen is shared, or nobody can tell, it names nothing, by the same rule as the
// top bar and the Media widget (org.nizho.widgets CaptureSource). It shows what the player reports and nothing else; the buttons are enabled by what the player
// says it can do (CanPlay, CanPause, CanGoNext, CanGoPrevious).
import QtQuick
import org.kde.plasma.plasmoid
import org.kde.plasma.core as PlasmaCore
import org.kde.plasma.private.mpris as Mpris
import org.nizho.dot
import org.nizho.widgets as Widgets
import "text.js" as Rules

PlasmoidItem {
    id: root
    Plasmoid.backgroundHints: PlasmaCore.Types.NoBackground
    preferredRepresentation: fullRepresentation

    Mpris.Mpris2Model { id: mpris }
    Widgets.CaptureSource { id: capture }
    Widgets.WidgetScene { id: scene }
    readonly property var player: mpris.currentPlayer

    function statusName(s) {
        if (s === Mpris.PlaybackStatus.Playing) return "Playing"
        if (s === Mpris.PlaybackStatus.Paused) return "Paused"
        if (s === Mpris.PlaybackStatus.Stopped) return "Stopped"
        return "Unknown"
    }
    readonly property var info: player ? ({
        hidden: capture.titlesHidden, identity: player.identity, status: statusName(player.playbackStatus),
        canPlay: player.canPlay, canPause: player.canPause, canGoNext: player.canGoNext,
        canGoPrevious: player.canGoPrevious, track: player.track, artist: player.artist,
        length: player.length, position: player.position }) : null
    readonly property var view: Rules.view(info, i18n)

    // The player does not announce its position, so it is read once a second, only while it plays and
    // someone can see the tile.
    Timer {
        interval: 1000
        repeat: true
        running: root.player !== null && root.player !== undefined && root.view.mode === "playing" && scene.shown
        triggeredOnStart: true
        onTriggered: root.player.updatePosition()
    }

    fullRepresentation: DotFrame {
        cols: 2
        rows: 1
        MediaTile {
            anchors.fill: parent
            view: root.view
            tr: i18n
            onPlayPause: {
                if (root.view.mode === "playing") root.player.Pause()
                else root.player.Play()
            }
            onPrevious: root.player.Previous()
            onNext: root.player.Next()
        }
    }
}
