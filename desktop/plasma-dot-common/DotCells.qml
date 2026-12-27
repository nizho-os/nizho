// Free-form dots in a device-pixel canvas. `dots` is an array of {x, y, d, c}: the centre and the diameter in
// logical pixels, and the colour, either a token name from `colors` (e.g. "fg", "dim") or a colour value.
// Every dot is snapped to whole device pixels for the screen: the diameter is rounded to at least one
// device pixel and the left and top edges to a device pixel, so no dot is blurred at 1.25x or 1.5x.
// DotNumber, DotBar and the other dot widgets are built on this item; it has no size of its own.
import QtQuick

Item {
    id: cells

    property var dots: []
    // Colour tokens: name -> colour. A dot whose c is not a name here uses c as the colour itself.
    property var colors: ({})

    // The scale of the window: Screen.devicePixelRatio is a whole number on Wayland (2 on a screen at 125 %).
    readonly property real dpr: Window.window ? Window.window.devicePixelRatio : 1
    readonly property int cellCount: dots ? dots.length : 0

    // The colour of a dot's token; an unknown token falls back to c as given.
    function colourOf(c) {
        return (colors && colors[c] !== undefined) ? colors[c] : c
    }

    Repeater {
        model: cells.dots
        Rectangle {
            required property var modelData
            readonly property int dDev: Math.max(1, Math.round(modelData.d * cells.dpr))
            // The 0.002 device px keeps float error in the logical-to-device conversion from landing a hair
            // below the pixel edge, which would draw the dot 1 px wider.
            x: (Math.round(modelData.x * cells.dpr - dDev / 2) + 0.002) / cells.dpr
            y: (Math.round(modelData.y * cells.dpr - dDev / 2) + 0.002) / cells.dpr
            width: dDev / cells.dpr
            height: width
            radius: width / 2
            color: cells.colourOf(modelData.c)
        }
    }
}
