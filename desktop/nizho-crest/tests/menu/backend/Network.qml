import QtQuick
// stands in for quick settings' backend: no radio is touched
QtObject {
    property bool hasWifi: true
    property bool hasWired: false
    property bool wifiOn: true
    property bool canSwitch: true
    property bool airplane: false
    property bool wired: false
    property string wifiName: "Home Wi-Fi"
    property int strength: 80
    property var calls: []
    function setWifi(on) { calls = calls.concat(on); wifiOn = on }
}
