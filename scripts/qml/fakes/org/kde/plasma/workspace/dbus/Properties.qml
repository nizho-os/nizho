import QtQuick

// Night Light as KWin would report it: set up and warming.
QtObject {
    property int busType
    property string service
    property string path
    property string iface
    property var properties: ({ enabled: true, running: true })
    function updateAll() {}
}
