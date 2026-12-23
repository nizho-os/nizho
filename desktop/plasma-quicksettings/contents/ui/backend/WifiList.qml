// The list of networks for the Wi-Fi page, and what can be done with one: the same calls KDE's own network
// popup makes. Loaded only while the page shows; scans and speed readings stop with it.
//
// plasma-api: org.kde.plasma.networkmanagement AppletProxyModel sourceModel
// plasma-api: org.kde.plasma.networkmanagement NetworkModel setDeviceStatisticsRefreshRateMs
// plasma-api: org.kde.plasma.networkmanagement Handler requestScan activateConnection addAndActivateConnection deactivateConnection removeConnection requestWifiCode wifiCodeReceived connectionActivationFailed enableAirplaneMode
// plasma-api: org.kde.plasma.networkmanagement Configuration airplaneModeEnabled
// plasma-api: org.kde.plasma.networkmanagement Enums Activating Activated Vpn Wired Wireless NoneSecurity OWE WpaEap Wpa2Eap Wpa3SuiteB192 DynamicWep Leap
// plasma-api: org.kde.plasma.networkmanagement NetworkModelItem UnavailableConnection
// plasma-api-roles: org.kde.plasma.networkmanagement NetworkModel ItemUniqueName Ssid Type ItemType ConnectionState SecurityType Signal ConnectionPath DevicePath SpecificPath RxBytes TxBytes ConnectionDetailsModel
// plasma-api-roles: org.kde.plasma.networkmanagement ConnectionDetailsModel detailLabel detailValue
//
// SPDX-License-Identifier: GPL-3.0-or-later

import QtQuick
import org.kde.plasma.networkmanagement as PlasmaNM

QtObject {
    id: wifi

    property string code                    // the text of the code to share, once asked for
    property string failed                  // name of the network that last could not be joined
    property string joining                 // name of the network being joined from here
    readonly property bool airplane: PlasmaNM.Configuration.airplaneModeEnabled

    // Sorted as KDE's popup sorts: in use first, then saved, then by signal.
    property QtObject networks: PlasmaNM.AppletProxyModel { sourceModel: wifi.source }
    property QtObject source: PlasmaNM.NetworkModel {}
    property QtObject handler: PlasmaNM.Handler {
        onWifiCodeReceived: (data, connectionName) => wifi.code = data
        onConnectionActivationFailed: (connectionPath, message) => { wifi.failed = wifi.joining; wifi.joining = "" }
    }

    // --- what one row is ---
    function name(model) { return model.ItemUniqueName }
    function strength(model) { return model.Signal }
    function received(model) { return model.RxBytes }
    function sent(model) { return model.TxBytes }
    // What KDE's own popup lists for the connection in use, in its words.
    function facts(model) { return model.ConnectionDetailsModel }
    function factName(fact) { return fact.detailLabel || "" }
    function factValue(fact) { return fact.detailValue || "" }
    function isWifi(model) { return model.Type === PlasmaNM.Enums.Wireless && model.ItemType !== PlasmaNM.NetworkModelItem.UnavailableConnection }
    function isWired(model) { return model.Type === PlasmaNM.Enums.Wired }
    function isVpn(model) { return model.Type === PlasmaNM.Enums.Vpn }
    function inUse(model) { return model.ConnectionState === PlasmaNM.Enums.Activated }
    function busy(model) { return model.ConnectionState === PlasmaNM.Enums.Activating }
    function saved(model) { return model.ConnectionPath !== "" }
    function open(model) { return model.SecurityType === PlasmaNM.Enums.NoneSecurity || model.SecurityType === PlasmaNM.Enums.OWE }
    // Networks that need more than a password are set up in the full window.
    function needsMore(model) {
        var s = model.SecurityType, E = PlasmaNM.Enums
        return s === E.WpaEap || s === E.Wpa2Eap || s === E.Wpa3SuiteB192 || s === E.DynamicWep || s === E.Leap
    }

    // --- what can be done ---
    function scan() { handler.requestScan() }
    function activate(model) {
        failed = ""
        joining = model.ItemUniqueName
        handler.activateConnection(model.ConnectionPath, model.DevicePath, model.SpecificPath)
    }
    function join(model, password) {
        failed = ""
        joining = model.ItemUniqueName
        if (password === "") handler.addAndActivateConnection(model.DevicePath, model.SpecificPath)
        else handler.addAndActivateConnection(model.DevicePath, model.SpecificPath, password)
    }
    function disconnect(model) { handler.deactivateConnection(model.ConnectionPath, model.DevicePath) }
    function forget(model) { handler.removeConnection(model.ConnectionPath) }
    function share(model) {
        code = ""
        handler.requestWifiCode(model.ConnectionPath, model.Ssid, model.SecurityType)
    }
    function setAirplane(on) {
        handler.enableAirplaneMode(on)
        PlasmaNM.Configuration.airplaneModeEnabled = on
    }
    function watchSpeed(model, on) { source.setDeviceStatisticsRefreshRateMs(model.DevicePath, on ? 2000 : 0) }
}
