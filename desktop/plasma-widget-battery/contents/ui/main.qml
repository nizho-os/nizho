// Battery widget, small or medium. From the source Plasma's own battery applet uses.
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
    Widgets.BatteryData { id: bat }

    fullRepresentation: BatteryView {
        size: Plasmoid.configuration.size === "M" ? "M" : "S"
        dark: scene.dark
        recede: scene.behindApp
        hue: Ribbon.tintHue(scene.wallpaperColour)
        tr: function (s, a, b) { return b !== undefined ? i18n(s, a, b) : a !== undefined ? i18n(s, a) : i18n(s) }
        hasBattery: bat.hasInternalBatteries
        percent: bat.percent
        low: Widgets.BatteryMath.isLow(bat.hasInternalBatteries, bat.stateName, bat.percent)
        icon: Words.batteryIcon(bat.hasInternalBatteries, bat.stateName, bat.pluggedIn)
        caption: Words.batteryCaption(bat.hasInternalBatteries, bat.stateName, bat.pluggedIn,
                                      bat.smoothedRemainingMsec, bat.percent, bat.chargeStopThreshold, i18n)
        devices: bat.devices

        Accessible.role: Accessible.StaticText
        Accessible.name: {
            var words = hasBattery ? i18n("Battery %1 percent", percent) + ", " + caption : caption
            if (size === "M")
                for (var i = 0; i < Math.min(2, devices.length); i++)
                    words += ". " + i18n("%1 %2 percent", devices[i].name, devices[i].percent)
            return words
        }
    }
}
