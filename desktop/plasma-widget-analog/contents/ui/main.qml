// Analog clock widget, small or large.
import QtQuick
import org.kde.plasma.core as PlasmaCore
import org.kde.plasma.plasmoid
import org.nizho.ribbon
import org.nizho.widgets as Widgets

PlasmoidItem {
    id: root
    Plasmoid.backgroundHints: PlasmaCore.Types.NoBackground
    // Its name on the desktop. In Plasma's own list it says "Ribbon", because Plasma has one with the plain name.
    Plasmoid.title: i18n("Analog clock")
    preferredRepresentation: fullRepresentation

    Widgets.WidgetScene { id: scene; desktop: Plasmoid.containment }
    Widgets.ClockData { id: clock }

    fullRepresentation: AnalogView {
        size: Plasmoid.configuration.size === "L" ? "L" : "S"
        dark: scene.dark
        recede: scene.behindApp
        hue: Ribbon.tintHue(scene.wallpaperColour)
        hours: clock.now.getHours()
        minutes: clock.now.getMinutes()
        city: clock.city
        longDate: clock.now.toLocaleDateString(Qt.locale(), "dddd, d MMMM")

        Accessible.role: Accessible.StaticText
        Accessible.name: i18n("Clock, %1", clock.now.toLocaleTimeString(Qt.locale(), Locale.ShortFormat))
    }
}
