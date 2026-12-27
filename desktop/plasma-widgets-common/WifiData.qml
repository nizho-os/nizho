// Wi-Fi from NetworkManager, as Plasma's own network applet reads it. Changes arrive as events; nothing polls.
//
// plasma-api: org.kde.plasma.networkmanagement EnabledConnections wirelessEnabled wirelessHwEnabled
// plasma-api: org.kde.plasma.networkmanagement AvailableDevices wirelessDeviceAvailable
// plasma-api: org.kde.plasma.networkmanagement Handler enableWireless
// plasma-api: org.kde.plasma.networkmanagement NetworkModel
// plasma-api-roles: org.kde.plasma.networkmanagement NetworkModel Type ConnectionState Ssid ItemUniqueName
// plasma-api: org.kde.plasma.networkmanagement Enums Activated Wireless
//
// SPDX-License-Identifier: GPL-3.0-or-later

import QtQuick
import org.kde.plasma.networkmanagement as PlasmaNM
import "MediaMath.js" as MediaMath

Item {
    id: data

    readonly property alias state: wifi
    // "" when names may be shown, else why not: the rule for media titles (CaptureSource.qml).
    property string hiddenWhy: source.titlesHidden
    // The name of the connected network; "" when not connected, and while the screen is shared or nobody can tell: the
    // name of a home network can lead to the home.
    readonly property string networkName: {
        if (hiddenWhy !== "")
            return ""
        for (var i = 0; i < rows.count; i++) {
            var o = rows.objectAt(i)
            if (o && o.row.Type === PlasmaNM.Enums.Wireless && o.row.ConnectionState === PlasmaNM.Enums.Activated)
                return MediaMath.clean(o.row.Ssid || o.row.ItemUniqueName)
        }
        return ""
    }

    function toggle() {
        var target = !wifi.actual
        if (wifi.request(target))
            handler.enableWireless(target)
    }

    CaptureSource { id: source }
    ToggleState {
        id: wifi
        available: devices.wirelessDeviceAvailable && enabled.wirelessHwEnabled
        actual: enabled.wirelessEnabled
    }
    PlasmaNM.EnabledConnections { id: enabled }
    PlasmaNM.AvailableDevices { id: devices }
    PlasmaNM.Handler { id: handler }
    readonly property PlasmaNM.NetworkModel networks: PlasmaNM.NetworkModel { }
    Instantiator {
        id: rows
        model: data.networks
        delegate: QtObject {
            required property var model
            readonly property var row: model
        }
    }
}
