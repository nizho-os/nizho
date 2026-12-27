// Privacy widget, small or medium. Reads the detector behind the top bar's dots; detects nothing itself.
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
    Widgets.PrivacyData { id: privacy }
    Widgets.RunCommand { id: runner }

    function clockTime(seconds) {
        return seconds > 0 ? new Date(seconds * 1000).toLocaleTimeString(Qt.locale(), Locale.ShortFormat) : ""
    }

    fullRepresentation: PrivacyView {
        size: Plasmoid.configuration.size === "M" ? "M" : "S"
        dark: scene.dark
        recede: scene.behindApp
        hue: Ribbon.tintHue(scene.wallpaperColour)
        tr: function (s, a, b) { return b !== undefined ? i18n(s, a, b) : a !== undefined ? i18n(s, a) : i18n(s) }
        available: privacy.available
        running: privacy.running
        rows: privacy.rows.map(function (r) {
            return { kind: r.kind, state: r.state, names: r.names, reported: r.reported, since: root.clockTime(r.since) }
        })
        onManageRequested: runner.run("app org.nizho.perms", function () {})

        Accessible.role: Accessible.Button
        Accessible.name: summary + ". " + i18n("Manage access")
        Accessible.onPressAction: manageRequested()
    }
}
