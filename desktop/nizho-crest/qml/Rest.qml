// The line at the top middle of a screen while Crest is "always" there: a small window of its own. Over
// windows it takes no input (the host gives it an empty input region). On the top bar's lower edge the rows
// that are drawn take a click, those and no others: the rest of the bar and the window below keep theirs.
// No colours or sizes here: they come from the look (`Look.line`, Line.qml). Nothing in it runs on a clock
// unless something plays.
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
    readonly property int above: look.line.boxH    // on the bar: so much of the window is above the bar's edge
    readonly property int lineWidth: media && media.live ? look.line.musicW : look.line.w
    signal clicked()
    // On the bar it stays while the panel is open: a click right after the pointer has rested here is for Crest
    // too, not for the bar's button above it.
    visible: shown || onBar
    color: "transparent"
    title: "Crest line"
    width: look.line.winW
    height: look.line.winH
    function takeClicks() {
        var x = (width - lineWidth) / 2, y = above - look.line.h
        Host.setMask(win, onBar ? [Qt.point(x, y), Qt.point(x + lineWidth, y), Qt.point(x + lineWidth, above), Qt.point(x, above)] : [], "line")
    }
    onOnBarChanged: takeClicks()
    onLineWidthChanged: takeClicks()
    HoverHandler { cursorShape: Qt.PointingHandCursor }
    TapHandler { onTapped: win.clicked() }
    Loader {
        anchors.fill: parent
        visible: win.shown
        Component.onCompleted: setSource(Host.lineUrl, { shell: win })
    }
}
