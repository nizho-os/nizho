// Frame of the Nizho look: the opaque face with a 1 px solid edge and the (still empty) tab row.
// `shell` is Shell.qml; it supplies the outline points and the look tokens. In reduced motion the
// outgoing shape is drawn as a second layer while the shapes cross-fade.
import QtQuick
import QtQuick.Shapes
import "pages.js" as Pages

Item {
    id: frame
    property var shell
    anchors.fill: parent
    readonly property int pageCount: Pages.pages.length   // the tab row is filled in later steps
    // the multisample layer only exists while something is drawn (none at flat idle)
    readonly property bool live: (shell.td > 0.01 || shell.p > 0.001 || shell.xfOn)

    component Face: Shape {
        property var face: frame.shell.facePts
        property var edge: frame.shell.edgePts
        anchors.fill: parent
        // flat idle: the outline collapses to a line along y = 0, which the 1 px edge would still draw
        visible: frame.live
        preferredRendererType: frame.shell.look.renderer === "curve" ? Shape.CurveRenderer : Shape.GeometryRenderer
        // Qt's software renderer smooths the shape itself and has no multisampling: a layer would only be a second copy
        layer.enabled: frame.shell.look.samples > 1 && frame.live && GraphicsInfo.api !== GraphicsInfo.Software
        layer.samples: frame.shell.look.samples
        ShapePath {
            fillColor: frame.shell.look.face
            strokeWidth: -1
            PathPolyline { path: face }
        }
        ShapePath {
            fillColor: "transparent"
            strokeColor: frame.shell.look.edge
            strokeWidth: 1 / frame.shell.dpr
            PathPolyline { path: edge }
        }
    }

    Face {
        face: frame.shell.facePts
        edge: frame.shell.edgePts
        opacity: frame.shell.mainOpacity
        z: frame.shell.oldOnTop ? 0 : 1
    }
    Face {
        visible: frame.live && frame.shell.xfOn
        face: frame.shell.oldFace
        edge: frame.shell.oldEdge
        opacity: frame.shell.oldOpacity
        z: frame.shell.oldOnTop ? 1 : 0
    }
}
