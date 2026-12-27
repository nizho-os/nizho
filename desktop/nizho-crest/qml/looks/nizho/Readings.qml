import QtQuick
import "menufile.js" as MenuFile

// Battery, network, sound, Bluetooth and brightness of this computer. The values come from the same files as the menu at the top right
// (org.nizho.quicksettings): its readers, its rules and its icon names are loaded from there, so the two places
// never disagree. Lives with what shows it; nothing is read before or after.
Item {
    id: sys
    property var shell
    property bool all: true       // false: the battery alone; the readers of network and sound take tens of milliseconds to load
    property bool controls: false // Bluetooth and the screen's brightness as well: Home
    readonly property string dir: shell && shell.host && shell.host.menuDir ? shell.host.menuDir : ""
    visible: false

    readonly property var menu: {
        if (!dir) return null
        try { return MenuFile.load(dir, "MenuText.js") }
        catch (e) { console.warn("readings: " + e); return null }
    }
    Loader { id: batteryLoader; source: sys.dir && sys.dir + "/backend/Battery.qml" }
    Loader { id: netLoader; source: sys.all && sys.dir ? sys.dir + "/backend/Network.qml" : "" }
    Loader { id: soundLoader; source: sys.all && sys.dir ? sys.dir + "/backend/Sound.qml" : "" }
    Loader { id: btLoader; source: sys.controls && sys.dir ? sys.dir + "/backend/Bluetooth.qml" : "" }
    Loader { id: screenLoader; source: sys.controls && sys.dir ? sys.dir + "/backend/Brightness.qml" : "" }
    readonly property var bluetooth: btLoader.item
    readonly property var screen: screenLoader.item
    readonly property var battery: batteryLoader.item
    readonly property var net: netLoader.item
    readonly property var sound: soundLoader.item

    readonly property bool hasBattery: !!menu && !!battery && battery.present
    readonly property bool low: hasBattery && menu.low(battery)     // the bar's own rule
    readonly property string batteryIcon: hasBattery ? menu.battery(battery) : ""

    readonly property bool hasNetwork: !!menu && !!net && (net.hasWifi || net.hasWired)
    readonly property string networkIcon: hasNetwork ? menu.network(net) : ""
    // how it is, never the network's name
    readonly property string networkNote: !hasNetwork ? "" : net.wired ? "Cable connected" : !net.hasWifi ? "Cable not connected"
        : !net.wifiOn ? "Wi-Fi off" : net.wifiName === "" ? "Wi-Fi not connected"
        : ({ "wifi-high": "Wi-Fi strong signal", "wifi-medium": "Wi-Fi fair signal", "wifi-low": "Wi-Fi weak signal" })[menu.wifiBars(net.strength)]

    readonly property bool hasSound: !!menu && !!sound && sound.hasOutput
    readonly property string soundIcon: hasSound ? menu.sound(sound) : ""
}
