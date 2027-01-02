// A Dot toggle square, 80 x 80 with the wall's stepped corners, holding one 48 px icon. mode "on" is an ink square
// with the icon in the tile colour, "off" a grey square with the icon in the caption colour, "na" (not available) has
// no square at all, only a faint icon; it is skipped by Tab, cannot be clicked and takes no key. Click, Space or Enter
// toggles; the arrow keys ask the group to move focus (moveRequested). Keyboard focus draws a 2 px ring in the mark
// colour, 4 px outside the square.
import QtQuick
import org.kde.kirigami as Kirigami
import org.nizho.widgets as Widgets

Item {
    id: sq

    property string icon
    // "on", "off" or "na". (Not named `state`: an Item has one.)
    property string mode: "off"
    property string accessibleName
    property string accessibleDescription
    signal toggled()
    signal moveRequested(int dx, int dy)

    readonly property bool dark: Kirigami.ColorUtils.brightnessForColor(Kirigami.Theme.backgroundColor) === Kirigami.ColorUtils.Dark
    readonly property var tone: Dot.colours("w", dark)
    readonly property var accent: Dot.accentTokens(Kirigami.Theme.highlightColor)
    readonly property bool available: mode !== "na"
    readonly property color squareColour: mode === "on" ? tone.fg : tone.dim
    readonly property color iconColour: mode === "on" ? tone.bg : (mode === "off" ? tone.sub : Dot.faint(dark))
    readonly property color ringColour: Dot.markColour(accent, dark)
    // The scale of the window: Screen.devicePixelRatio is a whole number on Wayland (2 on a screen at 125 %).
    readonly property real dpr: Window.window ? Window.window.devicePixelRatio : 1
    readonly property real step: Dot.snap(4, dpr)
    readonly property real ringWidth: Dot.snap(2, dpr)

    implicitWidth: 80
    implicitHeight: 80
    width: implicitWidth
    height: implicitHeight
    activeFocusOnTab: available
    enabled: available

    Accessible.role: Accessible.CheckBox
    Accessible.name: accessibleName
    Accessible.description: accessibleDescription
    Accessible.checkable: true
    Accessible.checked: mode === "on"
    Accessible.focusable: available
    Accessible.onPressAction: sq.activate()
    Accessible.onToggleAction: sq.activate()

    function activate() {
        if (available)
            toggled()
    }

    Rectangle {
        visible: sq.activeFocus
        z: 10
        antialiasing: false
        color: "transparent"
        x: -4; y: -4
        width: sq.width + 8; height: sq.height + 8
        border.width: sq.ringWidth
        border.color: sq.ringColour
    }
    Rectangle {
        visible: sq.available
        antialiasing: false
        color: sq.squareColour
        x: 0; width: sq.width
        y: sq.step; height: sq.height - sq.step * 2
    }
    Rectangle {
        visible: sq.available
        antialiasing: false
        color: sq.squareColour
        x: sq.step; width: sq.width - sq.step * 2
        y: 0; height: sq.height
    }
    DotIcon {
        anchors.centerIn: parent
        name: sq.icon
        fg: sq.iconColour
    }

    // Four of these leave hardly any empty part on their tile.
    Widgets.PressArea {
        anchors.fill: parent
        enabled: sq.available
        onClicked: { sq.forceActiveFocus(); sq.activate() }
    }

    Keys.onSpacePressed: activate()
    Keys.onReturnPressed: activate()
    Keys.onEnterPressed: activate()
    Keys.onLeftPressed: moveRequested(-1, 0)
    Keys.onRightPressed: moveRequested(1, 0)
    Keys.onUpPressed: moveRequested(0, -1)
    Keys.onDownPressed: moveRequested(0, 1)
}
