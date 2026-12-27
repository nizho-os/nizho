// Media widget, small or medium. Covers are shown only from this computer: nothing is fetched.
import QtQuick
import org.kde.plasma.core as PlasmaCore
import org.kde.plasma.plasmoid
import org.nizho.ribbon
import org.nizho.widgets as Widgets

PlasmoidItem {
    id: root
    Plasmoid.backgroundHints: PlasmaCore.Types.NoBackground
    preferredRepresentation: fullRepresentation

    Widgets.WidgetScene { id: scene; desktop: Plasmoid.containment }
    Widgets.MediaData {
        id: media
        shown: scene.shown
        // The small card has no times, only a short bar: once every few seconds moves it by a pixel or two.
        step: Plasmoid.configuration.size === "M" ? 1000 : Widgets.MediaMath.barStep(length)
    }

    fullRepresentation: MediaView {
        size: Plasmoid.configuration.size === "M" ? "M" : "S"
        dark: scene.dark
        recede: scene.behindApp
        hue: Ribbon.tintHue(scene.wallpaperColour)
        tr: function (s, a, b) { return b !== undefined ? i18n(s, a, b) : a !== undefined ? i18n(s, a) : i18n(s) }
        present: media.present
        playing: media.playing
        app: media.app
        title: media.title
        artist: media.artist
        art: media.art
        hiddenWhy: media.hiddenWhy
        elapsed: Widgets.MediaMath.time(media.position)
        total: media.length > 0 ? Widgets.MediaMath.time(media.length) : ""
        frac: media.length > 0 ? media.position / media.length : 0
        canPrevious: media.canPrevious
        canNext: media.canNext
        canToggle: media.canToggle
        onPlayPauseRequested: media.playPause()
        onPreviousRequested: media.previous()
        onNextRequested: media.next()

        Accessible.role: Accessible.StaticText
        Accessible.name: !present ? i18n("Media: no app is playing")
            : (playing ? i18n("Playing") : i18n("Paused")) + ": " + (!named ? heading + ", " + reason
                : title + (artist !== "" ? ", " + artist : "") + ", " + app)
    }
}
