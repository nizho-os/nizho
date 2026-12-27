import QtQuick
import "Icons.js" as Icons

// The volume of the sound output, on System and on Home. `sys` is Readings.qml.
LevelSlider {
    property var sys
    readonly property bool there: !!sys && sys.hasSound
    visible: there
    label: "Volume"
    path: there ? Icons.fill[sys.soundIcon] || "" : ""
    // louder than 100 % is shown as it is
    most: Math.max(100, there ? sys.sound.percent : 0)
    value: there ? sys.sound.percent : 0
    faint: there && sys.sound.muted
    onMoved: (v) => sys.sound.setPercent(v)
}
