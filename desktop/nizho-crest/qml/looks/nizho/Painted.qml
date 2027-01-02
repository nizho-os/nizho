import QtQuick
import Crest

// A path (256 x 256) in one colour, as large as the item. It is a picture made of so many pixels: in the smaller panel
// it is made of just those it is seen in, or every edge in it would be smeared.
Item {
    id: painted
    property var shell
    property string path
    property color color
    PathIcon {
        readonly property bool small: !!painted.shell && !!painted.shell.small
        readonly property real k: small ? painted.shell.dpr : 1
        // Qt makes a picture whole logical px large, and 20 of those are whole device pixels at every scale KDE offers.
        // The path takes the part of it that is as large as the item.
        width: small ? 20 * Math.ceil(painted.width * painted.shell.unit / 20) : painted.width
        height: small ? 20 * Math.ceil(painted.height * painted.shell.unit / 20) : painted.height
        box: small ? Qt.size(Math.round(painted.width * k) / painted.shell.win.dpr, Math.round(painted.height * k) / painted.shell.win.dpr) : Qt.size(0, 0)
        scale: small ? 1 / painted.shell.unit : 1
        transformOrigin: Item.TopLeft
        path: painted.path
        color: painted.color
    }
}
