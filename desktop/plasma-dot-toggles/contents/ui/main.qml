// Dot toggles: Wi-Fi, Do Not Disturb (moon), Night Light (sun) and microphone mute (mic) as four squares on a 1 x 1 tile.
// On is an ink square, off a grey one; a switch that is not available (no adapter, Night Light off in System Settings,
// no microphone) shows only a faint icon and is skipped by Tab. Arrow keys move between the squares, Space toggles.
// Every state is read from the system; a switch is asked to change and the square moves when the system answers.
import QtQuick
import org.kde.plasma.plasmoid
import org.kde.plasma.core as PlasmaCore
import org.kde.plasma.networkmanagement as PlasmaNM
import org.kde.plasma.private.brightnesscontrolplugin as BC
import org.kde.plasma.private.volume as Vol
import org.kde.plasma.workspace.dbus as DBus
import org.nizho.dot
import org.nizho.widgets as Widgets
import "text.js" as Toggles

PlasmoidItem {
    id: root
    Plasmoid.backgroundHints: PlasmaCore.Types.NoBackground
    preferredRepresentation: fullRepresentation

    PlasmaNM.EnabledConnections { id: enabledConnections }
    PlasmaNM.AvailableDevices { id: devices }
    PlasmaNM.Handler { id: handler }
    // The same reading as in the Ribbon: also on while an app holds notifications back, and off when a time is over.
    Widgets.DndData { id: dnd }
    DBus.Properties {
        id: nightLight
        busType: DBus.BusType.Session
        service: "org.kde.KWin"
        path: "/org/kde/KWin/NightLight"
        iface: "org.kde.KWin.NightLight"
    }

    readonly property var source: Vol.PreferredDevice.source
    readonly property var system: ({
        wifi: { available: devices.wirelessDeviceAvailable === true && enabledConnections.wirelessHwEnabled === true,
                on: enabledConnections.wirelessEnabled },
        dnd: { available: dnd.state.available, on: dnd.state.actual },
        night: { available: nightLight.properties.available === true && nightLight.properties.enabled === true,
                 on: nightLight.properties.inhibited === false },
        mic: { available: source !== null && source !== undefined, on: source ? source.muted === true : undefined }
    })
    readonly property var list: Toggles.items(system, i18n)

    function toggle(id) {
        switch (id) {
        case "wifi":
            handler.enableWireless(!enabledConnections.wirelessEnabled)
            break
        case "dnd":
            dnd.toggle()
            break
        case "night":
            BC.NightLightInhibitor.toggleInhibition()
            break
        case "mic":
            if (source)
                source.muted = !source.muted
            break
        }
    }

    fullRepresentation: DotFrame {
        DotTile {
            id: tile
            anchors.fill: parent
            kind: "w"

            Accessible.role: Accessible.Grouping
            Accessible.name: Toggles.tileName(i18n)

            // The wall's grid: 80 px squares, 8 px apart, centred on the tile (it overhangs the 20 px padding by 8).
            Repeater {
                id: squares
                // A fixed count: the squares are never rebuilt when a state changes (a model that is a new array each
                // time made the Repeater clear and rebuild its delegates, which crashed plasmawindowed).
                model: 4
                DotSquare {
                    required property int index
                    readonly property var modelData: root.list[index]
                    x: Dot.padding - 8 + (index % 2) * 88
                    y: Dot.padding - 8 + Math.floor(index / 2) * 88
                    icon: modelData.icon
                    mode: modelData.mode
                    accessibleName: modelData.name
                    accessibleDescription: modelData.description
                    onToggled: root.toggle(modelData.id)
                    onMoveRequested: function (dx, dy) {
                        var i = Toggles.neighbour(root.list, index, dx, dy)
                        if (i !== index)
                            squares.itemAt(i).forceActiveFocus()
                    }
                }
            }
        }
    }
}
