// The menu's ground: its own background and 1 px border, square against the bar and with the two lower
// corners cut at 45 degrees (the approved stills, and the same 10 px cut as every Nizho pop-up).
// Drawn on device pixels, so the straight edges stay sharp at 1.25x.
//
// SPDX-License-Identifier: GPL-3.0-or-later

import QtQuick
import QtQuick.Shapes

Item {
    id: frame
    required property Theme t
    property int cut: 10
    readonly property real dpr: Window.window ? Window.window.devicePixelRatio : 1   // not the screen's, see Hairline.qml
    readonly property int deviceWidth: Math.round(width * dpr)
    readonly property int deviceHeight: Math.round(height * dpr)
    readonly property int line: Math.max(1, Math.floor(dpr))
    readonly property int bite: Math.round(cut * dpr)

    component Outline: ShapePath {
        id: outline
        property real inset
        property real corner
        property real w
        property real h
        strokeWidth: -1
        strokeColor: "transparent"
        startX: inset; startY: inset
        PathLine { x: outline.w - outline.inset; y: outline.inset }
        PathLine { x: outline.w - outline.inset; y: outline.h - outline.inset - outline.corner }
        PathLine { x: outline.w - outline.inset - outline.corner; y: outline.h - outline.inset }
        PathLine { x: outline.inset + outline.corner; y: outline.h - outline.inset }
        PathLine { x: outline.inset; y: outline.h - outline.inset - outline.corner }
        PathLine { x: outline.inset; y: outline.inset }
    }

    Shape {
        width: frame.deviceWidth
        height: frame.deviceHeight
        scale: 1 / frame.dpr
        transformOrigin: Item.TopLeft
        preferredRendererType: Shape.CurveRenderer
        Outline { fillColor: frame.t.edge; inset: 0; corner: frame.bite; w: frame.deviceWidth; h: frame.deviceHeight }
        Outline { fillColor: frame.t.bg; inset: frame.line; corner: frame.bite - 0.6 * frame.line; w: frame.deviceWidth; h: frame.deviceHeight }
    }
}
