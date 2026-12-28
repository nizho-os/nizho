// Calendar widget: day, day and month, or month.
import QtQuick
import org.kde.plasma.core as PlasmaCore
import org.kde.plasma.plasmoid
import org.nizho.ribbon
import org.nizho.widgets as Widgets

PlasmoidItem {
    id: root
    Plasmoid.backgroundHints: PlasmaCore.Types.NoBackground
    // Its name on the desktop. In Plasma's own list it says "Ribbon", because Plasma has one with the plain name.
    Plasmoid.title: i18n("Calendar")
    preferredRepresentation: fullRepresentation

    Widgets.WidgetScene { id: scene; desktop: Plasmoid.containment }
    Widgets.ClockData { id: clock }

    // Changes only when the day does, so the month is not rebuilt every minute.
    readonly property string day: Qt.formatDate(clock.now, "yyyy-MM-dd")

    fullRepresentation: CalendarView {
        size: ["S", "M", "L"].indexOf(Plasmoid.configuration.size) >= 0 ? Plasmoid.configuration.size : "S"
        dark: scene.dark
        recede: scene.behindApp
        hue: Ribbon.tintHue(scene.wallpaperColour)
        date: new Date(Number(root.day.slice(0, 4)), Number(root.day.slice(5, 7)) - 1, Number(root.day.slice(8, 10)))

        Accessible.role: Accessible.StaticText
        Accessible.name: clock.now.toLocaleDateString(Qt.locale(), Locale.LongFormat)
    }
}
