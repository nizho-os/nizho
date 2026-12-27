import QtQuick
QtObject {
    property bool hasOutput: true
    property int percent: 62
    property bool muted: false
    property var calls: []
    function setPercent(v) { calls = calls.concat(v); percent = v }
}
