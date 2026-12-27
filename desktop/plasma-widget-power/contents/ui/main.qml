// Power mode widget, small or medium.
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
    Widgets.PowerData { id: power }

    fullRepresentation: PowerView {
        size: Plasmoid.configuration.size === "M" ? "M" : "S"
        dark: scene.dark
        recede: scene.behindApp
        hue: Ribbon.tintHue(scene.wallpaperColour)
        tr: function (s, a, b) { return b !== undefined ? i18n(s, a, b) : a !== undefined ? i18n(s, a) : i18n(s) }
        usable: power.usable
        active: power.activeProfile
        modes: (power.usable ? Array.from(power.profiles) : ["power-saver", "balanced", "performance"]).map(function (id) {
            return { id: id, name: Words.modeName(id, i18n), icon: Words.modeIcon(id) }
        })
        notice: Widgets.PowerMath.notice(power.isPowerProfileDaemonInstalled, power.profiles, power.errorShown,
                                         power.profileHolds, power.activeProfile, power.inhibitionReason,
                                         power.degradationReason, i18n)
        blocked: power.inhibitionReason !== "" ? "performance" : ""
        onChosen: function (id) { power.setProfile(id) }

        Accessible.role: Accessible.Grouping
        Accessible.name: notice !== "" ? i18n("Power mode. %1", notice) : i18n("Power mode")
    }
}
