import QtQuick

// A radio's switch: round, dark while it is on.
Button {
    property bool on: false
    current: on
    fill: look.track
    radius: width / 2
    iconSize: Math.round(width * 0.23) * 2
    iconColor: on ? look.face : look.ink
    Accessible.checkable: true
    Accessible.checked: on
}
