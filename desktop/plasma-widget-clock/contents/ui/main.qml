// Clock widget, small or medium.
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
    Widgets.ClockData { id: clock }

    fullRepresentation: ClockView {
        size: Plasmoid.configuration.size === "M" ? "M" : "S"
        dark: scene.dark
        recede: scene.behindApp
        hue: Ribbon.tintHue(scene.wallpaperColour)
        dayName: Qt.locale().dayName(clock.now.getDay(), Locale.LongFormat)
        dateText: clock.now.toLocaleDateString(Qt.locale(), "d MMMM")
        longDate: clock.now.toLocaleDateString(Qt.locale(), "dddd, d MMMM")
        city: clock.city
        timeText: clock.timeText
        ampm: clock.twelveHour ? clock.now.toLocaleTimeString(Qt.locale(), "AP") : ""

        Accessible.role: Accessible.StaticText
        Accessible.name: i18n("Clock, %1, %2", clock.timeText + " " + ampm, clock.now.toLocaleDateString(Qt.locale(), Locale.LongFormat))
    }
}
