import QtQuick
import "Icons.js" as Icons

// The brightness of the screen, on System and on Home. `screen` is backend/Brightness.qml of quick settings; a
// screen whose brightness cannot be read has no bar.
LevelSlider {
    property var screen
    readonly property bool there: !!screen && screen.percent >= 0
    visible: there
    label: there && screen.name !== "" ? "Brightness of " + screen.name : "Brightness"
    path: Icons.sun
    least: 1
    value: there ? screen.percent : 0
    onMoved: (v) => screen.setPercent(v)
}
