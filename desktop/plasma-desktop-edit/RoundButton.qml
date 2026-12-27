// The 24 px round marks on a widget in edit mode: remove, and the corner to drag.
import QtQuick
import org.nizho.ribbon

Rectangle {
    id: mark

    required property var host
    property string icon
    property bool hot: false

    width: 24; height: 24; radius: 12
    color: hot ? host.t.tileh : host.t.sf
    border.width: host.px(1)
    border.color: host.t.edgeh
    Icon { host: mark.host; name: mark.icon; size: 14; x: mark.host.px(5); y: x }
}
