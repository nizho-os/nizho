import QtQuick

// Stands in for cover.h in the QML tests: it draws nothing and tells what it was asked. A picture is
// "read" at once, or when the test says so (`slow`, then `arrive()`).
Item {
    property string next
    property bool ready: true
    property var broken: []     // addresses without a picture in them
    readonly property bool pictured: shown !== "" && broken.indexOf(shown) < 0
    property bool fromTop: false
    property string icon
    property string note
    property size box
    property rect r
    property point corner
    property real cut
    property real k: 1
    property real shift
    property color tile
    property real tileShown
    property color ink
    property real iconSize
    property real noteSize

    property bool slow: false
    property string shown       // the address of the picture that is seen
    property int shows: 0
    onNextChanged: ready = !slow || next === ""
    function arrive() { ready = true }
    function show() { shown = next; shows++ }
    function clear() { next = ""; shown = ""; ready = true }
}
