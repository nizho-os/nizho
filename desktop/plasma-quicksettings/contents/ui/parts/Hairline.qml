// A thin line of whole screen pixels at every scale: 1 below 200 %, 2 from there. It keeps the place it is given;
// what is drawn moves to the nearest pixel, by less than one.
//
// The scale is the window's own: Screen.devicePixelRatio is a whole number on Wayland (2 on a screen at 125 %).
//
// SPDX-License-Identifier: GPL-3.0-or-later

import QtQuick

Item {
    id: hair
    property alias color: drawn.color
    property bool upright: false            // the caller gives the height, else the width
    readonly property real ratio: Window.window ? Window.window.devicePixelRatio : 1
    readonly property real thick: Math.max(1, Math.floor(ratio)) / ratio

    width: upright ? thick : 0
    height: upright ? 0 : thick

    // Sizes in screen pixels: without OpenGL, Qt makes a rectangle with a part of a pixel in it one or two larger.
    Rectangle { id: drawn; scale: 1 / hair.ratio; transformOrigin: Item.TopLeft }

    // Where it is in the window can change without a word here (a list that scrolls, a page that slides), so it is
    // looked at when a picture is about to be drawn, and only then.
    function place() {
        var from = mapToItem(null, 0, 0), to = mapToItem(null, width, height), r = ratio, n = Math.round(thick * r)
        var x = Math.round(from.x * r), y = Math.round(from.y * r)
        drawn.x = x / r - from.x
        drawn.y = y / r - from.y
        drawn.width = upright ? n : Math.round(to.x * r) - x
        drawn.height = upright ? Math.round(to.y * r) - y : n
    }
    Connections {
        target: hair.visible ? hair.Window.window : null
        function onAfterAnimating() { hair.place() }
    }
}
