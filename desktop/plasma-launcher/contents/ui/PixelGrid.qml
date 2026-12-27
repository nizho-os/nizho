// Where an item stands on the pixels of the screen, for a shape that is drawn in screen pixels and scaled back:
//     Shape { x: grid.x; y: grid.y; scale: 1 / grid.ratio; transformOrigin: Item.TopLeft }
// Its points then count in screen pixels from the item's corner, moved to the nearest whole one.
//
// The scale is the window's own: Screen.devicePixelRatio is a whole number on Wayland (2 on a screen at 125 %).
//
// SPDX-License-Identifier: GPL-3.0-or-later

import QtQuick

QtObject {
    id: grid
    required property Item item
    property bool active: true
    readonly property real ratio: item.Window.window ? item.Window.window.devicePixelRatio : 1
    property real x: 0
    property real y: 0
    property int width: 0
    property int height: 0

    // A line of so many pixels at 100 %, as whole screen pixels: the part of a pixel is left out.
    function thick(pixels) { return Math.max(1, Math.floor(pixels * ratio)) }

    // A panel or a page can move the item without a word here, so it is looked at when a picture is about to be drawn.
    function place() {
        var from = item.mapToItem(null, 0, 0), to = item.mapToItem(null, item.width, item.height)
        var left = Math.round(from.x * ratio), top = Math.round(from.y * ratio)
        x = left / ratio - from.x
        y = top / ratio - from.y
        width = Math.round(to.x * ratio) - left
        height = Math.round(to.y * ratio) - top
    }
    readonly property Connections watch: Connections {
        target: grid.active && grid.item.visible ? grid.item.Window.window : null
        function onAfterAnimating() { grid.place() }
    }
}
