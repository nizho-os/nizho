// A Dot tile: rounded square (or circle) in one of three kinds, with a visible focus ring.
import QtQuick
import org.kde.kirigami as Kirigami
import org.nizho.dot

Rectangle {
    id: tile

    property string kind: "w"
    property string shape: "square"
    readonly property bool dark: Kirigami.ColorUtils.brightnessForColor(Kirigami.Theme.backgroundColor) === Kirigami.ColorUtils.Dark
    readonly property color bg: Dot.colours(kind, dark).bg
    readonly property color fg: Dot.colours(kind, dark).fg

    implicitWidth: Dot.tile
    implicitHeight: Dot.tile
    radius: shape === "circle" ? Math.min(width, height) / 2 : Dot.radius
    color: bg
    activeFocusOnTab: true

    Accessible.role: Accessible.Pane

    Rectangle {
        anchors.fill: parent
        anchors.margins: -3
        radius: tile.radius + 3
        color: "transparent"
        border.width: 2
        border.color: tile.fg
        visible: tile.activeFocus
    }
}
