import QtQuick
QtObject {
    property string name: ""
    property int percent: 45
    property var calls: []
    function setPercent(v) { calls = calls.concat(v); percent = v }
}
