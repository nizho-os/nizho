// The frame of a Dot widget: lays its content out at the widget wall's size for cols x rows tiles and
// scales it by a whole number, so every dot and tile edge stays on whole device pixels. Extra space stays
// transparent; the content is never stretched and never scaled by a fraction.
import QtQuick
import QtQuick.Layouts

Item {
    id: frame

    // Plasma mirrors its widgets in a language written from the right. A tile is one drawing, so it stays as it is.
    LayoutMirroring.enabled: false
    LayoutMirroring.childrenInherit: true

    property int cols: 1
    property int rows: 1
    readonly property real baseW: Dot.frameSize(cols, rows).w
    readonly property real baseH: Dot.frameSize(cols, rows).h
    // The scale of the window: Screen.devicePixelRatio is a whole number on Wayland (2 on a screen at 125 %).
    readonly property real dpr: Window.window ? Window.window.devicePixelRatio : 1
    // Content is drawn in the base size, then scaled by the whole number s (at least 1).
    readonly property int s: Math.max(1, Math.floor(Math.min(width / baseW, height / baseH)))
    readonly property bool isDotFrame: true
    default property alias content: canvas.data

    implicitWidth: baseW
    implicitHeight: baseH
    Layout.preferredWidth: baseW
    Layout.preferredHeight: baseH
    Layout.minimumWidth: baseW
    Layout.minimumHeight: baseH

    Item {
        id: canvas
        width: frame.baseW
        height: frame.baseH
        transformOrigin: Item.TopLeft
        x: Dot.snap((frame.width - frame.baseW * frame.s) / 2, frame.dpr)
        y: Dot.snap((frame.height - frame.baseH * frame.s) / 2, frame.dpr)
        scale: frame.s
    }
}
