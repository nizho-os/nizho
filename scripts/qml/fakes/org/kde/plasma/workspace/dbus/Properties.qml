import QtQuick

// Night Light as KWin would report it: set up and warming. And the link of a Wi-Fi card, in kbit/s, and what an access
// point says about its security.
QtObject {
    property int busType
    property string service
    property string path
    property string iface
    property var properties: iface.indexOf(".AccessPoint") > 0 ? AccessPoints.said[path] || {} : iface.indexOf(".Wireless") > 0 ? { Bitrate: 585000 } : { enabled: true, running: true }
    function updateAll() {}
}
