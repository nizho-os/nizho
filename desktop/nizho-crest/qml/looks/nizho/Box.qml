import QtQuick

// A rectangle that ends exactly where it says. Qt's software renderer grows a `Rectangle` to whole px of its
// own coordinates, so at 125 or 150 % a 3 px line would be drawn 4 px high. Here those are device pixels.
// (A Shape is exact too, but draws two frames for each change.)
Item {
    id: box
    property real dpr: 1
    property bool small: false      // on a page of the smaller panel, where dpr has the scale of the page in it (Rect.qml)
    property color color
    property real topLeftRadius: 0
    property real topRightRadius: 0
    property real bottomLeftRadius: 0
    property real bottomRightRadius: 0
    Rectangle {
        width: Math.round(box.width * box.dpr); height: Math.round(box.height * box.dpr)
        scale: 1 / box.dpr
        transformOrigin: Item.TopLeft
        color: box.color
        radius: box.small ? 0.01 : 0        // as in Rect.qml: nothing under it may be left out
        topLeftRadius: box.topLeftRadius * box.dpr; topRightRadius: box.topRightRadius * box.dpr
        bottomLeftRadius: box.bottomLeftRadius * box.dpr; bottomRightRadius: box.bottomRightRadius * box.dpr
    }
}
