import QtQuick

// Stand-in for the dock's own icon item (desktop/nizho-ribbon-dock/taskicon.cpp): the same names, nothing drawn.
Item {
    property string icon
    property color tint
    property real drawn
    property real plate
    property real dpr
    readonly property real box: plate
}
