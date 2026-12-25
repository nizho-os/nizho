import QtQuick
import QtQuick.Window
import "Motion.js" as Motion

// The name of the app under the pointer: an opaque bubble above the dock, its own layer window with no input, so it can
// sit above the dock's window (the dock's window is only as tall as the dock). Shown by the dock after Motion.LABEL_DELAY_MS.
Window {
    id: lw
    required property var dock
    property real dpr: dock.dpr
    readonly property real z: dock.sizeFactor
    readonly property real fs: Math.round(13 * z)
    readonly property real boxW: Math.round((metrics.advanceWidth + 22 * z) * dpr) / dpr
    readonly property real boxH: Math.round(28 * z * dpr) / dpr
    readonly property real wantLeft: Math.round(dock.labelCx - boxW / 2)
    readonly property bool wanted: dock.labelText !== ""
    // keep the last text while fading out so the bubble does not empty first
    property string text: ""
    // Called later, once the dock's own bindings have settled: the text changes a moment before the position does.
    function show() { if (!wanted) return; text = dock.labelText; place(); visible = true; Host.grabWhen(lw, "label") }
    onWantedChanged: if (wanted) Qt.callLater(show); else visible = false
    Component.onCompleted: Qt.callLater(show)
    onWantLeftChanged: if (visible) Qt.callLater(place)
    Connections { target: dock; function onLabelTextChanged() { if (lw.wanted) Qt.callLater(lw.show) } }
    function place() { Host.placeLabel(lw, Math.max(0, Math.min(Math.round(wantLeft), Math.floor(dock.width - boxW) - 4)), Math.round(dock.dockH - dock.labelTop + Motion.LABEL_GAP * z)) }

    color: "transparent"
    flags: Qt.FramelessWindowHint | Qt.WindowTransparentForInput
    width: Math.ceil(boxW)
    height: Math.ceil(boxH)
    visible: false
    screen: dock.screen

    TextMetrics { id: metrics; text: lw.text; font.pixelSize: lw.fs; font.weight: Font.Medium }
    Rectangle {
        anchors.fill: parent
        radius: Math.round(8 * lw.z)
        color: dock.pal.menu
        border.color: dock.pal.menuedge
        border.width: 1
        Text {
            anchors.centerIn: parent
            text: lw.text
            textFormat: Text.PlainText
            color: dock.pal.ink
            font.pixelSize: lw.fs
            font.weight: Font.Medium
        }
    }
}
