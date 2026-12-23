import QtQuick

QtObject {
    property bool raiseMaximumVolume: false
    property int saved: 0
    function save() { saved++ }
}
