import QtQuick
import "Icons.js" as Icons

// A place on a page that has nothing to show yet: a dashed outline with the kind's icon, and in one of them the words.
Item {
    id: place
    property var shell
    readonly property var look: shell.look
    property string icon              // "": the words stand in the middle
    property string words             // up to two lines
    property bool adds: false         // a plus in a circle instead of the icon
    property string name              // under it
    property real nameY: height + 16
    function s(v) { return Math.round(v * shell.dpr) / shell.dpr }
    Accessible.role: Accessible.StaticText
    Accessible.name: words.replace("\n", " ")
    Accessible.ignored: words === ""

    Dashes { anchors.fill: parent; shell: place.shell; color: place.look.rail }
    Icon {
        shell: place.shell
        visible: !place.adds && place.icon !== ""
        size: place.words !== "" ? 36 : 28
        x: place.s((place.width - size) / 2); y: place.s((place.height - size) / 2 - (place.words !== "" ? 34 : 0))
        path: place.icon
        color: place.look.ink2
    }
    Rect {
        shell: place.shell
        visible: place.adds
        x: place.s((place.width - width) / 2); y: place.s(28); width: place.s(44); height: width; radius: width / 2
        color: place.look.track
        Icon { shell: place.shell; size: 20; x: place.s((parent.width - size) / 2); y: x; path: Icons.plus; color: place.look.ink }
    }
    Text {
        visible: place.words !== ""
        x: 8; y: place.s(place.adds ? 88 : place.icon !== "" ? 102 : (place.height - height) / 2); width: place.width - 16
        horizontalAlignment: Text.AlignHCenter
        textFormat: Text.PlainText
        wrapMode: Text.Wrap
        text: place.words
        color: place.look.ink
        font.family: place.look.serif
        font.pixelSize: 20
        Accessible.ignored: true
    }
    Text {
        visible: text !== ""
        y: place.s(place.nameY)
        textFormat: Text.PlainText
        text: place.name
        color: place.look.ink2
        font.pixelSize: 13
        Accessible.ignored: true
    }
}
