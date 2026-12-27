// A Dot tile in one of three kinds with a visible focus ring (inside the edge). The square tile has the wall's stepped corner:
// two crossing rectangles, each 4 px short of the edge on one axis, so the corners are transparent and every
// edge is pixel-exact. A circle tile (the analog clock) is a plain round rectangle.
import QtQuick
import org.kde.kirigami as Kirigami

Item {
    id: tile

    // "w" tile, "inv" inverted tile, "acc" signal orange.
    property string kind: "w"
    property string shape: "square"
    // True only on a tile that can be clicked: then it joins the Tab order and shows the focus ring.
    property bool interactive: false
    readonly property bool dark: Kirigami.ColorUtils.brightnessForColor(Kirigami.Theme.backgroundColor) === Kirigami.ColorUtils.Dark
    // The mark (signal orange, or Nizho green when the desktop's accent is that green) fills an "acc" tile.
    readonly property var accent: Dot.accentTokens(Kirigami.Theme.highlightColor)
    readonly property color bg: kind === "acc" ? accent.fill : Dot.colours(kind, dark).bg
    readonly property color fg: Dot.colours(kind, dark).fg
    // Focus ring: the mark in its small-mark shade; on an accent tile it is ink.
    readonly property color ringColour: kind === "acc" ? accent.on : Dot.markColour(accent, dark)
    // Caption/foot colour and the unlit colour of bars: solid, already blended over the tile.
    readonly property color sub: Dot.colours(kind, dark).sub
    readonly property color dim: kind === "acc" ? accent.dim : Dot.colours(kind, dark).dim
    // The step and the ring are whole device pixels (at 1.25x: 5 and 3 device px).
    // The scale of the window: Screen.devicePixelRatio is a whole number on Wayland (2 on a screen at 125 %).
    readonly property real dpr: Window.window ? Window.window.devicePixelRatio : 1
    readonly property real step: Dot.snap(4, dpr)
    readonly property real ringWidth: Dot.snap(2, dpr)
    readonly property bool square: shape !== "circle"

    implicitWidth: Dot.tile
    implicitHeight: Dot.tile
    activeFocusOnTab: interactive

    Accessible.role: Accessible.Pane

    // Focus ring: 2 px INSIDE the tile edge, one step in from it (the wall's .focus::after), in the mark colour.
    Rectangle {
        objectName: "focusRing"
        z: 10
        visible: tile.interactive && tile.activeFocus
        antialiasing: false
        color: "transparent"
        x: tile.step; y: tile.step
        width: tile.width - tile.step * 2; height: tile.height - tile.step * 2
        radius: tile.square ? 0 : Math.min(width, height) / 2
        border.width: tile.ringWidth
        border.color: tile.ringColour
    }

    Rectangle {
        objectName: "bodyWide"
        visible: tile.square
        antialiasing: false
        color: tile.bg
        x: 0; width: tile.width
        y: tile.step; height: tile.height - tile.step * 2
    }
    Rectangle {
        objectName: "bodyTall"
        visible: tile.square
        antialiasing: false
        color: tile.bg
        x: tile.step; width: tile.width - tile.step * 2
        y: 0; height: tile.height
    }
    Rectangle {
        objectName: "bodyRound"
        visible: !tile.square
        anchors.fill: parent
        radius: Math.min(width, height) / 2
        color: tile.bg
    }
}
