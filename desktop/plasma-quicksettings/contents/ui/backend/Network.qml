// Wi-Fi and cable, read from Plasma's own network module (plasma-nm). The only file that imports it.
// Nothing here scans for networks.
//
// plasma-api: org.kde.plasma.networkmanagement EnabledConnections wirelessEnabled wirelessHwEnabled
// plasma-api: org.kde.plasma.networkmanagement AvailableDevices wirelessDeviceAvailable wiredDeviceAvailable
// plasma-api: org.kde.plasma.networkmanagement Handler enableWireless
// plasma-api: org.kde.plasma.networkmanagement Configuration airplaneModeEnabled
// plasma-api: org.kde.plasma.networkmanagement NetworkModel
// plasma-api-roles: org.kde.plasma.networkmanagement NetworkModel ConnectionState Type ItemUniqueName Signal SecurityType
// plasma-api: org.kde.plasma.networkmanagement Enums Activated Wired Wireless WpaEap Wpa2Eap Wpa3SuiteB192 DynamicWep Leap
//
// SPDX-License-Identifier: GPL-3.0-or-later

import QtQuick
import QtQml.Models
import org.kde.plasma.networkmanagement as PlasmaNM

QtObject {
    id: net

    readonly property bool hasWifi: devices.wirelessDeviceAvailable
    readonly property bool hasWired: devices.wiredDeviceAvailable
    readonly property bool wifiOn: enabled.wirelessEnabled
    // False when a hardware switch keeps the radio off.
    readonly property bool canSwitch: hasWifi && enabled.wirelessHwEnabled
    readonly property bool airplane: PlasmaNM.Configuration.airplaneModeEnabled
    property bool wired: false        // a cable connection is up
    property string wifiName          // the Wi-Fi network in use, or empty
    property bool sharing: false      // the Wi-Fi card is busy with this computer's own hotspot (main.qml)
    property bool codeCanJoin: false  // the Wi-Fi network in use can be joined with a code to scan
    property int strength: 0          // its signal, 0 to 100

    function setWifi(on) { handler.enableWireless(on) }

    function recount() {
        var cable = false, name = "", signal = 0, code = false
        for (var i = 0; i < list.count; i++) {
            var row = list.objectAt(i)
            if (!row || !row.active) continue
            if (row.kind === PlasmaNM.Enums.Wired) cable = true
            else if (row.kind === PlasmaNM.Enums.Wireless && !sharing) { name = row.name; signal = row.signalStrength; code = !row.needsMore }
        }
        wired = cable
        wifiName = name
        codeCanJoin = code
        strength = signal
    }

    onSharingChanged: recount()

    property QtObject enabled: PlasmaNM.EnabledConnections {}
    property QtObject devices: PlasmaNM.AvailableDevices {}
    property QtObject handler: PlasmaNM.Handler {}
    property Instantiator list: Instantiator {
        model: PlasmaNM.NetworkModel {}
        delegate: QtObject {
            required property var model
            readonly property bool active: model.ConnectionState === PlasmaNM.Enums.Activated
            readonly property int kind: model.Type
            readonly property string name: model.ItemUniqueName
            readonly property int signalStrength: model.Signal
            // As needsMore() in WifiList.qml: a company network has no code that joins it.
            readonly property bool needsMore: [PlasmaNM.Enums.WpaEap, PlasmaNM.Enums.Wpa2Eap, PlasmaNM.Enums.Wpa3SuiteB192,
                                               PlasmaNM.Enums.DynamicWep, PlasmaNM.Enums.Leap].indexOf(model.SecurityType) >= 0
            onActiveChanged: net.recount()
            onKindChanged: net.recount()
            onNameChanged: net.recount()
            onSignalStrengthChanged: net.recount()
            onNeedsMoreChanged: net.recount()
        }
        onObjectAdded: net.recount()
        onObjectRemoved: net.recount()
    }
}
