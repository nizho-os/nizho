import QtQuick
QtObject {
    property bool hasAdapter: true
    property bool on: false
    property int connected: 0
    property string deviceName: ""
    property var calls: []
    function setOn(value) { calls = calls.concat(value); on = value }
}
