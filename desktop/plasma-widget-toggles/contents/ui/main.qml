// Quick toggles widget, small or medium. Each tile shows what the system reports.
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
    Widgets.WifiData { id: wifi }
    Widgets.BluetoothData { id: bluetooth }
    Widgets.DndData { id: dnd }
    Widgets.NightLightData { id: night }

    function row(id, name, icon, s, onText) {
        return { id: id, name: name, icon: icon, on: s.on, available: s.available, failed: s.failed,
                 sub: !s.available ? i18n("Not available") : s.failed ? i18n("Could not switch")
                    : s.pending ? i18n("Switching") : s.on ? (onText || i18n("On")) : i18n("Off") }
    }

    fullRepresentation: TogglesView {
        size: Plasmoid.configuration.size === "M" ? "M" : "S"
        dark: scene.dark
        recede: scene.behindApp
        hue: Ribbon.tintHue(scene.wallpaperColour)
        tr: function (s, a, b) { return b !== undefined ? i18n(s, a, b) : a !== undefined ? i18n(s, a) : i18n(s) }
        switches: [
            root.row("wifi", i18n("Wi-Fi"), "wifi-high", wifi.state, wifi.networkName),
            root.row("bluetooth", i18n("Bluetooth"), "bluetooth", bluetooth.state, ""),
            root.row("dnd", i18n("Do Not Disturb"), "bell-slash", dnd.state, ""),
            // Paused: something (an app showing a film, or a shortcut) holds the colour change off.
            root.row("night", i18n("Night light"), "moon", night.state, night.inhibited ? i18n("Paused") : "")
        ]
        onToggled: (id) => ({ wifi: wifi, bluetooth: bluetooth, dnd: dnd, night: night })[id].toggle()
    }
}
