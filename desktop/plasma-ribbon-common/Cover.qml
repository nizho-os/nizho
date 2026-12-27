// The cover the app sent, or the music-note tile when it sent none that is on this computer. The source is
// filtered again here: nothing but file: and data: images is ever loaded.
import QtQuick
import "Dial.js" as Dial
import org.nizho.widgets as Widgets

Item {
    id: cover

    required property var host
    property string art
    property int size: 56
    property int corner: 10
    property int note: 24
    readonly property bool shown: picture.status === Image.Ready

    width: size
    height: size

    Rectangle {
        objectName: "tile"
        visible: !cover.shown
        anchors.fill: parent
        radius: cover.corner
        color: cover.host.t.tile
        Icon { host: cover.host; name: "music-notes"; size: cover.note; tint: cover.host.t.lo
               x: cover.host.px((cover.size - size) / 2); y: x }
    }
    Image {
        id: picture
        objectName: "picture"
        visible: cover.shown
        anchors.fill: parent
        source: Widgets.MediaMath.localArt(cover.art)
        fillMode: Image.PreserveAspectCrop
        clip: true
        asynchronous: true
        sourceSize.height: Math.round(cover.size * cover.host.dpr * cover.host.s)
    }
    Image {
        visible: cover.shown
        anchors.fill: parent
        sourceSize: Qt.size(Math.round(cover.size * cover.host.dpr * cover.host.s), Math.round(cover.size * cover.host.dpr * cover.host.s))
        source: "data:image/svg+xml;utf8," + encodeURIComponent(Dial.corners(cover.size, cover.corner, String(cover.host.t.sf)))
    }
}
