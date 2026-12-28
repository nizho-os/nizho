// World clock widget: one city (small) or up to three (medium). Offline: nothing is looked up.
import QtQuick
import org.kde.plasma.core as PlasmaCore
import org.kde.plasma.plasmoid
import org.nizho.ribbon
import org.nizho.widgets as Widgets

PlasmoidItem {
    id: root
    Plasmoid.backgroundHints: PlasmaCore.Types.NoBackground
    // Its name on the desktop. In Plasma's own list it says "Ribbon", because Plasma has one with the plain name.
    Plasmoid.title: i18n("World clock")
    preferredRepresentation: fullRepresentation

    Widgets.WidgetScene { id: scene; desktop: Plasmoid.containment }
    readonly property var zones: Plasmoid.configuration.timeZones.filter(function (z) { return z !== "" }).slice(0, 3)

    function choose() {
        var action = Plasmoid.internalAction("configure")
        if (action)
            action.trigger()
    }

    function entry(data) {
        return {
            name: data.cityName, time: data.timeText,
            ampm: data.twelveHour ? data.zoneNow.toLocaleTimeString(Qt.locale(), "AP") : "",
            day: Words.dayWord(data.dayDiff, i18n),
            difference: Words.difference(data.zoneOffset, data.localOffset, i18n),
            line: Words.cityLine(data.zoneOffset, data.localOffset, data.dayDiff, i18n)
        }
    }

    Instantiator {
        id: clocks
        model: root.zones
        delegate: Widgets.ZoneData { required property string modelData; zone: modelData }
    }

    fullRepresentation: WorldView {
        id: view
        size: Plasmoid.configuration.size === "M" ? "M" : "S"
        dark: scene.dark
        recede: scene.behindApp
        hue: Ribbon.tintHue(scene.wallpaperColour)
        tr: function (s, a, b) { return b !== undefined ? i18n(s, a, b) : a !== undefined ? i18n(s, a) : i18n(s) }
        cities: {
            var out = []
            for (var i = 0; i < clocks.count; i++) {
                var data = clocks.objectAt(i)
                if (data)
                    out.push(root.entry(data))
            }
            return out
        }
        onChooseRequested: root.choose()

        Accessible.role: empty ? Accessible.Button : Accessible.StaticText
        Accessible.name: empty ? i18n("Choose a city")
            : cities.slice(0, small ? 1 : 3).map(function (c) { return i18n("%1, %2, %3", c.name, c.time + " " + c.ampm, c.line) }).join(". ")
        Accessible.onPressAction: if (empty) root.choose()
    }
}
