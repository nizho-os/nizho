// Frame of the Nizho look: the opaque face with a 1 px solid edge and the (still empty) tab row.
// `shell` is Shell.qml; it supplies the outline points and the look tokens. In reduced motion the
// outgoing shape is drawn as a second layer while the shapes cross-fade.
import QtQuick
import QtQuick.Shapes
import "pages.js" as Pages
import "Icons.js" as Icons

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

    // ---- what is on the face: nothing without the media service (the QML tests of the frame) ----
    readonly property bool hasMedia: !!shell.media
    function s(v) { return Math.round(v * shell.dpr) / shell.dpr }

    // Reading the two fonts for the first time cost a frame of 40 to 90 ms in the middle of the
    // first swell, so they are read when Crest starts, while nothing is drawn.
    TextMetrics { id: sans; font.pixelSize: 13; text: "Ag" }
    TextMetrics { id: serifFont; font.family: frame.shell.look.serif; font.pixelSize: 36; text: "Ag" }
    readonly property real fontsRead: hasMedia ? sans.width + serifFont.width : 0

    // the tab's face fades in during the last part of the swell, and out as the panel opens
    Loader {
        id: tabFace
        z: 2
        x: frame.s((frame.width - 2 * frame.shell.look.geo.tabHalfW) / 2)
        active: frame.hasMedia && frame.shell.media.available && frame.shell.mapped && frame.shell.td > 0.01
        visible: opacity > 0.01
        opacity: Math.max(0, Math.min(1, (frame.shell.td / frame.shell.look.geo.tideDepth - 0.6) / 0.4))
                 * Math.max(0, 1 - frame.shell.p * 8) * frame.shell.mainOpacity
        sourceComponent: MediaTab { shell: frame.shell; visible: tabFace.visible }
    }

    Item {
        id: panel
        z: 2
        x: frame.s(frame.width / 2 - frame.shell.look.geo.openHalfW)
        width: 2 * frame.shell.look.geo.openHalfW
        height: frame.shell.look.geo.openDepth + frame.shell.look.geo.hillMax
        // in once the shape is nearly there, so nothing hangs over its edge
        opacity: Math.max(0, Math.min(1, (frame.shell.p - 0.82) / 0.18)) * frame.shell.mainOpacity
        visible: opacity > 0.01

        Loader {
            active: frame.hasMedia && frame.shell.mapped && (frame.shell.wantOpen || frame.shell.p > 0.001)
            sourceComponent: MediaPage { shell: frame.shell; visible: panel.visible }
        }
        // the tab row: the pages that exist. The one that is open sits down in the hill.
        Icon {
            visible: frame.hasMedia
            x: frame.s(44 - size / 2)
            y: frame.s(315)
            size: 22
            path: Icons.house
            color: frame.shell.look.ink
            Accessible.role: Accessible.PageTab
            Accessible.name: "Home"
            Accessible.selected: true
        }
        // the accent on the hill, under the open page's icon
        Shape {
            visible: frame.hasMedia && frame.shell.p > 0.999
            x: -panel.x
            preferredRendererType: Shape.CurveRenderer
            ShapePath {
                fillColor: "transparent"
                strokeColor: frame.shell.look.accent
                strokeWidth: 2
                capStyle: ShapePath.RoundCap
                PathPolyline { path: frame.hillLine(panel.visible ? frame.shell.edgePts : [], panel.x) }
            }
        }
    }

    // the part of the lower edge that is the hill under the first tab
    function hillLine(pts, left) {
        var out = [], low = frame.shell.look.geo.openDepth - 2
        for (var i = 0; i < pts.length; i++)
            if (pts[i].y > low + 2.5 && pts[i].x - left > 8 && pts[i].x - left < 100)
                out.push(Qt.point(pts[i].x, pts[i].y - 0.5))
        return out
    }
}
