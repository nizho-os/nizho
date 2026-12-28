// Timer widget, small or medium.
import QtQuick
import org.kde.plasma.core as PlasmaCore
import org.kde.plasma.plasmoid
import org.nizho.ribbon
import org.nizho.widgets as Widgets

PlasmoidItem {
    id: root
    Plasmoid.backgroundHints: PlasmaCore.Types.NoBackground
    // Its name on the desktop. In Plasma's own list it says "Ribbon", because Plasma has one with the plain name.
    Plasmoid.title: i18n("Timer")
    preferredRepresentation: fullRepresentation

    Widgets.WidgetScene { id: scene; desktop: Plasmoid.containment }
    Widgets.TimerData {
        id: timer
        store: Plasmoid.configuration
        shown: scene.shown
        onFinished: (endedAt, minutes) => {
            done.text = i18n("%1 min timer, finished at %2", minutes, root.clockTime(endedAt))
            done.sendEvent()
        }
    }
    Widgets.TimerAlert {
        id: done
        title: i18n("Timer finished")
    }
    // A timer that ended while the desktop shell was not running is reported as soon as it is back.
    Component.onCompleted: timer.tick()

    function clockTime(ms) {
        return ms > 0 ? new Date(ms).toLocaleTimeString(Qt.locale(), Locale.ShortFormat) : ""
    }

    fullRepresentation: TimerView {
        size: Plasmoid.configuration.size === "M" ? "M" : "S"
        dark: scene.dark
        recede: scene.behindApp
        hue: Ribbon.tintHue(scene.wallpaperColour)
        tr: function (s, a, b) { return b !== undefined ? i18n(s, a, b) : a !== undefined ? i18n(s, a) : i18n(s) }
        phase: timer.phase
        minutes: timer.minutes
        remaining: Widgets.TimerMath.text(timer.leftMs)
        frac: timer.leftMs / (timer.minutes * 60000)
        at: root.clockTime(timer.stamp)
        onStartRequested: timer.start()
        onPauseRequested: timer.pause()
        onResumeRequested: timer.resume()
        onStopRequested: timer.stop()
        onLengthChosen: (m) => timer.choose(m)

        Accessible.role: Accessible.StaticText
        Accessible.name: i18n("Timer") + ": " + stateWord + ", " + remaining + (phase === "idle" ? "" : ", " + line)
    }
}
