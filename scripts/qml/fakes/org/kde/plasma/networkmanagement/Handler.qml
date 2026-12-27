import QtQuick

QtObject {
    property var calls: []
    signal wifiCodeReceived(string data, string connectionName)
    signal connectionActivationFailed(string connectionPath, string message)
    function enableWireless(on) { calls.push(on) }
    function requestScan() {}
    function activateConnection(c, d, s) { calls.push(["activate", c]) }
    function addAndActivateConnection(d, s, password) { calls.push(["join", s, password === undefined ? "" : password]) }
    function deactivateConnection(c, d) { calls.push(["disconnect", c]) }
    function removeConnection(c) { calls.push(["forget", c]) }
    property bool slow: false               // the code comes later, sent by the test
    function requestWifiCode(c, ssid, type) { if (!slow) wifiCodeReceived("WIFI:S:" + ssid + ";;", ssid) }
    function enableAirplaneMode(on) { calls.push(["airplane", on]) }
}
