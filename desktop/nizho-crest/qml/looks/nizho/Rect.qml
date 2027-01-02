import QtQuick

// A rectangle on a page or in the strip. Where the panel has its full size it is Qt's own. In the smaller panel its
// sides lie on whole device pixels and it is drawn in those: under any other scale Qt's software renderer makes a
// circle uneven and a line one pixel thicker (see Box.qml).
Item {
    id: rect
    property var shell
    property color color
    property real radius: 0
    property real topLeftRadius: radius
    property real topRightRadius: radius
    property real bottomLeftRadius: radius
    property real bottomRightRadius: radius
    property real rim: 0             // the border, inside the sides
    property color rimColor
    Rectangle {
        readonly property bool small: !!rect.shell.small
        readonly property real k: small ? rect.shell.dpr : 1
        readonly property real x0: Math.round(rect.x * k)
        readonly property real y0: Math.round(rect.y * k)
        // half a side stays half a side: a circle is one after rounding too
        function round(r) { return !small ? r : 2 * r >= Math.min(rect.width, rect.height) - 0.01 ? Math.min(width, height) / 2 : r * k }
        x: small ? x0 / k - rect.x : 0
        y: small ? y0 / k - rect.y : 0
        width: small ? Math.round((rect.x + rect.width) * k) - x0 : rect.width
        height: small ? Math.round((rect.y + rect.height) * k) - y0 : rect.height
        scale: 1 / k
        transformOrigin: Item.TopLeft
        color: rect.color
        // Four corners of their own are drawn as a path, smooth under any scale. One radius for all is drawn from a
        // picture of the corner: a little sharper, and only good at full size.
        function own(r) { return !small && r === rect.radius ? undefined : round(r) }
        // never 0 when small, though its corners may be: for a square one Qt leaves out what lies under it, and that by a
        // whole pixel too much when its place is a hair off after the scale. The wallpaper would show there as a line.
        radius: small ? Math.max(0.01, round(rect.radius)) : rect.radius
        topLeftRadius: own(rect.topLeftRadius); topRightRadius: own(rect.topRightRadius)
        bottomLeftRadius: own(rect.bottomLeftRadius); bottomRightRadius: own(rect.bottomRightRadius)
        border.width: small && rect.rim > 0 ? Math.max(1, Math.round(rect.rim * k)) : rect.rim
        border.color: rect.rimColor
        border.pixelAligned: !small      // it is whole device pixels already; Qt would round it once more
    }
}
