// The line at the top middle of a screen while Crest is "always" there: a small window of its own that
// takes no input (the host gives it an empty input region). No colours or sizes here: they come from the
// look (`Look.line`, Line.qml). Nothing in it runs on a clock unless something plays.
import QtQuick
import QtQuick.Window

Window {
    id: win
    readonly property var look: Look
    readonly property var media: typeof Media !== "undefined" ? Media : null
    property real dpr: 1          // the window's own scale, set by the host
    readonly property bool low: Host.low   // the battery is low
    property bool shown: false    // set by the host: nothing covers the screen, no tab, no dots in this place
    property bool onBar: false    // it lies on the top bar's lower edge, not over windows
    visible: shown
    color: "transparent"
    title: "Crest line"
    width: look.line.winW
    height: look.line.winH
    Loader {
        anchors.fill: parent
        Component.onCompleted: setSource(Host.lineUrl, { shell: win })
    }
}
