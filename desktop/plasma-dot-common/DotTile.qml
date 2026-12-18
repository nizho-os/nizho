// A Dot tile in one of three kinds with a visible focus ring. The square tile has the wall's stepped corner:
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
    readonly property color bg: Dot.colours(kind, dark).bg
    readonly property color fg: Dot.colours(kind, dark).fg
    // Caption/foot colour and the unlit colour of bars: solid, already blended over the tile.
    readonly property color sub: Dot.colours(kind, dark).sub
    readonly property color dim: Dot.colours(kind, dark).dim
    // The step and the ring are whole device pixels (at 1.25x: 5 and 3 device px).
    readonly property real step: Dot.snap(4, Screen.devicePixelRatio)
    readonly property real ringWidth: Dot.snap(2, Screen.devicePixelRatio)
    readonly property bool square: shape !== "circle"

    implicitWidth: Dot.tile
    implicitHeight: Dot.tile
    activeFocusOnTab: interactive

    Accessible.role: Accessible.Pane

    // Focus ring: the same stepped outline in fg, ringWidth outside the tile and drawn behind it.
    Item {
        z: -1
        anchors.fill: parent
        visible: tile.interactive && tile.activeFocus
        Rectangle {
            visible: tile.square
            antialiasing: false
            color: tile.fg
            x: -tile.ringWidth; width: tile.width + tile.ringWidth * 2
            y: tile.step - tile.ringWidth; height: tile.height - tile.step * 2 + tile.ringWidth * 2
        }
        Rectangle {
            visible: tile.square
            antialiasing: false
            color: tile.fg
            x: tile.step - tile.ringWidth; width: tile.width - tile.step * 2 + tile.ringWidth * 2
            y: -tile.ringWidth; height: tile.height + tile.ringWidth * 2
        }
        Rectangle {
            visible: !tile.square
            anchors.fill: parent
            anchors.margins: -tile.ringWidth
            radius: width / 2
            color: tile.fg
        }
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
