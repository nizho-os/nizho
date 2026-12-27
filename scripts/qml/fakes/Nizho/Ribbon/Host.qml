pragma Singleton
import QtQuick

// Stand-in for the dock's Host (desktop/nizho-ribbon-dock/main.cpp): what its menu reads, and calls that do nothing.
QtObject {
    readonly property bool testHooks: false
    readonly property bool autoHide: false
    readonly property string theme: "light"
    function placeFullScreen(window) {}
    function log(what, values) {}
}
