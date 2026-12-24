import QtQuick
import QtQuick.Shapes

// One Phosphor path in one colour, `size` px square.
Shape {
    id: icon
    property string path
    property color color
    property real size: 20
    width: size
    height: size
    preferredRendererType: Shape.CurveRenderer
    ShapePath {
        fillColor: icon.color
        strokeWidth: -1
        scale: Qt.size(icon.size / 256, icon.size / 256)
        PathSvg { path: icon.path }
    }
}
