import QtQuick

QtObject {
    property bool isSilent: false
    property var calls: []
    property ListModel displays: ListModel {
        ListElement { displayName: "display1"; label: "Thamarai 27"; isInternal: false; brightness: 30; maxBrightness: 100 }
        ListElement { displayName: "display0"; label: "Built-in"; isInternal: true; brightness: 110; maxBrightness: 200 }
    }
    function setBrightness(name, value) { calls.push([name, value]) }
}
