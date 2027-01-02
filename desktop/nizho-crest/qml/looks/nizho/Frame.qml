// Frame of the Nizho look: the opaque face with a 1 px solid edge, the tab, the pages and the strip below them.
// `shell` is Shell.qml; it supplies the outline and the springs. Nothing here runs on a clock of its own:
// every place and every opacity is a function of `p` (0 tab .. 1 panel), `td` (how far the tab is out), the
// page and the song, so each move can turn round anywhere. One thing stays one thing on the way: the cover
// and the line of the song. In reduced motion nothing travels; the outgoing shape is drawn as a second layer
// while the shapes cross-fade.
import QtQuick
import QtQuick.Shapes
import Crest
import "../.."
import "../../Contour.js" as Contour
import "../../Motion.js" as Motion
import "Icons.js" as Icons

Item {
    id: frame
    property var shell
    anchors.fill: parent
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

    // ---- where things are ----
    function s(v) { return Math.round(v * shell.dpr) / shell.dpr }
    function mix(a, b, t) { return a + (b - a) * t }
    function between(a, b, t) { return Qt.rgba(mix(a.r, b.r, t), mix(a.g, b.g, t), mix(a.b, b.b, t), 1) }
    function ramp(v, a, b) { return Motion.ramp(v, a, b) }
    readonly property var look: shell.look
    readonly property var geo: shell.geo
    readonly property var media: shell.media || null
    readonly property bool hasMedia: !!media          // not in every QML test of the frame
    readonly property real px: 1 / shell.dpr
    readonly property real cx: width / 2
    readonly property real p: Math.max(0, Math.min(1, shell.p))
    readonly property real pull: Math.min(1, shell.td / geo.tideDepth)
    readonly property real half: mix(shell.halfTab || geo.tabHalfW, geo.openHalfW, p)
    readonly property real leftWall: s(cx - half)
    readonly property real wall: s(cx + half) - leftWall       // the width of the shape between its walls
    readonly property real depth: s(shell.dEff === undefined ? shell.td * (1 - p) + geo.openDepth * p : shell.dEff)
    // the tab's things hang on its lower edge, the strip on the panel's
    readonly property real ride: (1 - p) * (shell.td - geo.tideDepth + (shell.lean ? look.timing.leanPx * shell.lean.at * pull : 0))
    readonly property real low: depth - geo.openDepth
    // the text column of the tab and of Home; `from` is the left wall as the open panel sees it
    readonly property real column: look.column(p, 2 * geo.page.openHalfW, geo.unit)
    readonly property real from: leftWall - s(cx - geo.openHalfW)
    readonly property real tabShown: 1 - ramp(p, 0.02, 0.30)
    readonly property real rowShown: ramp(p, 0.80, 0.97)
    readonly property bool panelUp: !!shell.wantOpen || p > 0.001
    readonly property bool hasMusic: hasMedia && media.available
    // Does the tab hold the song, or time and battery (a push while nothing plays)?
    readonly property bool tabMusic: hasMusic && !shell.glance

    // Reading the two fonts for the first time cost a frame of 40 to 90 ms in the middle of the
    // first swell, so they are read when Crest starts, while nothing is drawn.
    TextMetrics { id: sans; font.pixelSize: 13; text: "Ag" }
    TextMetrics { id: serifFont; font.family: frame.look.serif; font.pixelSize: 36; text: "Ag" }
    readonly property real fontsRead: hasMedia ? sans.width + serifFont.width : 0

    property Song song: Song {
        media: frame.media
        cover: cover
        seen: frame.hasMedia && frame.shell.mapped && !frame.shell.resting
        plain: !!frame.shell.reduced
        plainMs: frame.look.timing.fadeMs
        frameS: frame.shell.frameS || 1 / 60
        slow: frame.shell.slow || 1
        seconds: frame.look.timing.pageS
        hurryS: frame.look.timing.pressS
        waitMs: frame.look.timing.coverWaitMs
        lineDevicePx: (frame.shell.wantOpen ? 212 * frame.geo.unit : 263) * frame.shell.dpr
        counts: !!frame.shell.wantOpen
    }

    // The line of the song, on the tab's lower edge. At rest it is the line of Rest.qml, 200 wide at the very top, and
    // the tab takes it down with its edge; without Rest=always it comes with the tab. What is still to come is the
    // edge itself.
    Item {
        id: line
        z: 3
        anchors.fill: parent
        readonly property bool fromRest: !!frame.shell.always
        readonly property real q: frame.pull
        readonly property bool warns: fromRest && !!frame.shell.low
        readonly property bool told: frame.song.known && !frame.song.hidden && frame.tabMusic
        // as wide as the line at rest is at this moment (Line.qml)
        readonly property real restW: frame.hasMedia && frame.media.live ? frame.look.line.musicW : frame.look.line.w
        readonly property real endL: frame.leftWall + frame.geo.tideCorner
        readonly property real endR: frame.leftWall + frame.wall - frame.geo.tideCornerR
        readonly property real a: frame.s(fromRest ? frame.mix(frame.cx - restW / 2, endL, q) : endL)
        readonly property real b: frame.s(fromRest ? frame.mix(frame.cx + restW / 2, endR, q) : endR)
        readonly property real thick: frame.s(fromRest ? frame.mix(frame.look.line.h, 2, q) : 2)
        readonly property real lift: fromRest && frame.shell.barShown ? -frame.look.line.h * (1 - q) : 0
        readonly property real upTo: told ? frame.s(a + (b - a) * frame.song.share) : a
        visible: opacity > 0.003 && (frame.live || fromRest)
        opacity: frame.tabShown * frame.shell.mainOpacity * (told ? 1 : fromRest ? 1 - frame.ramp(q, 0, 0.35) : 0)
        Accessible.role: Accessible.ProgressBar
        Accessible.name: "Track position"
        Accessible.description: told ? Math.round(frame.song.played * 100) + " %" : ""
        Accessible.ignored: !told || frame.panelUp
        // the middle of the line from x0 to x1, from right to left
        function path(x0, x1) {
            if (!(x1 > x0)) return []
            var low = frame.live ? frame.along(Contour.lowerEdge(frame.shell.facePts || []), x0, x1) : []
            if (low.length < 2) low = [Qt.point(x1, 0), Qt.point(x0, 0)]
            return low.map(function (c) { return Qt.point(c.x, lift + Math.max(0, c.y - thick) + thick / 2) })
        }
        Box {   // the rim it has at rest, until the tab's own face is there
            visible: line.fromRest && line.q < 0.1
            dpr: frame.shell.dpr
            y: line.lift
            x: line.a - frame.px; width: line.b - line.a + 2 * frame.px; height: line.thick + frame.px
            bottomLeftRadius: 3; bottomRightRadius: 3
            color: frame.look.face
        }
        component Stretch: Shape {
            id: stretch
            property real from
            property real to
            property alias color: area.fillColor
            anchors.fill: parent
            visible: opacity > 0.003 && to > from
            preferredRendererType: Shape.CurveRenderer
            ShapePath { id: area; strokeWidth: -1; PathPolyline { path: stretch.visible ? frame.band(line.path(stretch.from, stretch.to), line.thick) : [] } }
        }
        Stretch {
            from: line.a; to: line.b
            opacity: line.fromRest ? 1 - frame.ramp(line.q, 0.5, 1) : 0
            color: line.warns ? frame.between(frame.look.warn, frame.look.track, line.q) : frame.look.blend(frame.mix(0.66, 0.13, line.q))
        }
        // a low battery: at rest the line tells that and no place in the song, in the tab it is the song's again
        Stretch { from: line.a; to: line.upTo; color: frame.look.accent; opacity: line.warns ? frame.ramp(line.q, 0.2, 0.7) : 1 }
    }

    // ---- what is on the face, cut off at its walls ----
    Item {
        id: inside
        z: 2
        visible: frame.live
        opacity: frame.shell.mainOpacity
        x: frame.leftWall; width: frame.wall
        height: frame.depth + frame.geo.hillMax * frame.rowShown
        clip: true

        // where the picture is; its edges are on whole device pixels
        readonly property rect pictureAt: {
            var wide = cover.wide, x = frame.s(frame.mix(13, frame.px, frame.p)), y = frame.s(frame.mix(5, 0, frame.p) + frame.ride)
            return Qt.rect(x, y, frame.s(frame.mix(35, frame.px + wide, frame.p)) - x, frame.s(frame.mix(27, frame.geo.pageDepth, frame.p) + frame.ride) - y)
        }
        readonly property point pictureCorner: Qt.point(frame.px, frame.depth - frame.px)
        readonly property real pictureCut: Math.max(0, Math.min(frame.mix(frame.geo.tideCornerR, frame.geo.openCorner, frame.p), frame.depth / 2) - frame.px)

        // The picture: 22 px in the tab, the left side of Home in the panel, one and the same all the way.
        Cover {
            id: cover
            readonly property real unit: frame.geo.unit
            readonly property real wide: frame.look.pictureW(2 * frame.geo.page.openHalfW) * unit
            readonly property Item home: pages.count > 0 && frame.look.pages[0].id === "home" ? pages.itemAt(0) : null
            width: frame.panelUp ? wide + 2 : 40; height: frame.panelUp ? frame.geo.pageDepth + 2 : 32
            x: home ? frame.s(home.side * unit * frame.p) : 0
            opacity: frame.mix(frame.tabMusic ? 1 : 0, home ? home.fade * (home.item ? home.item.picture : 1) : 0, frame.p)
            visible: opacity > 0.003 && frame.hasMedia
            box: Qt.size(Math.ceil(wide * frame.shell.dpr), Math.ceil(frame.geo.pageDepth * frame.shell.dpr))
            icon: frame.hasMedia && !frame.song.hidden ? frame.media.icon : ""
            note: Icons.musicNote
            ink: frame.look.ink2
            tile: frame.look.hover
            tileShown: frame.ramp(frame.p, 0, 0.5)
            iconSize: frame.mix(22, 128 * unit, frame.p)
            noteSize: frame.mix(20, 96 * unit, frame.p)
            r: inside.pictureAt
            corner: inside.pictureCorner
            cut: inside.pictureCut
            k: frame.ramp(frame.song.cross.at, 0.05, 0.95)
            shift: frame.shell.reduced ? 0 : frame.song.dir * frame.mix(3, 14 * unit, frame.p) * (1 - frame.song.cross.at)
            Accessible.role: Accessible.Graphic
            Accessible.name: "Cover picture"
            Accessible.ignored: !pictured
        }
        Loader {
            id: tabFace
            active: (glance || frame.hasMusic) && frame.shell.mapped && (frame.shell.td > 0.01 || frame.panelUp)
            y: frame.s(frame.ride)
            x: glance ? frame.s((frame.wall - 2 * frame.geo.tabHalfW) / 2) : 0
            opacity: frame.tabShown
            visible: opacity > 0.003 && frame.shell.td > 0.01
            readonly property bool glance: !!frame.shell.glance
            readonly property var it: frame
            readonly property var shell: frame.shell
            sourceComponent: glance ? timeTab : songTab
            Component { id: songTab; MediaTab { shell: tabFace.shell; frame: tabFace.it } }
            Component { id: timeTab; Glance { shell: tabFace.shell } }
        }

        // The pages, and the strip below: laid out in the sizes of the drawing and drawn `unit` times as large.
        PageShell { id: inner; win: frame.shell }
        // Home comes out of the tab, so it follows the frame; the same numbers as the page sees them
        QtObject {
            id: outside
            readonly property real p: frame.p
            readonly property real column: frame.column / inner.unit
            readonly property real from: frame.from / inner.unit
            readonly property real wall: frame.wall / inner.unit
            readonly property real low: frame.low / inner.unit
            readonly property real rowShown: frame.rowShown
            readonly property var song: frame.song
            function ramp(v, a, b) { return Motion.ramp(v, a, b) }
        }
        Item {
            id: panel
            x: -frame.from
            width: 2 * inner.geo.openHalfW
            height: inner.geo.openDepth + inner.geo.hillMax
            scale: inner.unit
            transformOrigin: Item.TopLeft
            function s(v) { return Math.round(v * inner.dpr) / inner.dpr }

            // Each page is there while it is open, and while it goes: to the side the next one does not come from.
            // Home comes with the panel part by part (MediaPage.qml), any other page as a whole.
            Repeater {
                id: pages
                model: frame.hasMedia ? frame.look.pages : []
                Loader {
                    id: slot
                    required property int index
                    required property var modelData
                    readonly property bool open: frame.shell.openPage === index
                    readonly property bool out: frame.shell.mapped && frame.panelUp
                    readonly property bool parts: modelData.id === "home"
                    property Spring shown: Spring {
                        to: slot.open ? 1 : 0
                        seconds: frame.look.timing.pageS
                        seen: slot.out && frame.p > 0.5
                        plain: !!frame.shell.reduced
                        frameS: frame.shell.frameS || 1 / 60
                        slow: frame.shell.slow || 1
                    }
                    readonly property real side: (index < frame.shell.openPage ? -1 : 1) * 36 * (1 - shown.place)
                    readonly property real fade: Math.max(0, 2 * shown.at - 1)
                    x: panel.s(side)
                    y: parts ? 0 : panel.s(-40 * (1 - frame.p))
                    opacity: fade * (parts ? 1 : frame.ramp(frame.p, 0.50, 0.95))
                    visible: opacity > 0.01
                    enabled: open
                    readonly property bool wanted: out && (open || shown.at > 0.01)
                    function fill() { if (wanted) setSource(modelData.file, parts ? { shell: inner, frame: outside } : { shell: inner }); else source = "" }
                    onWantedChanged: fill()
                    Component.onCompleted: if (wanted) fill()
                }
            }
        }
        Connections {
            target: frame.shell
            ignoreUnknownSignals: true
            function onFocusFirst() {
                var slot = pages.itemAt(frame.shell.openPage)
                if (!(slot && slot.item && slot.item.focusFirst()) && strip.item) strip.item.focusTabs()
            }
        }
        Loader {
            id: strip
            active: frame.hasMedia && frame.shell.mapped && frame.panelUp
            y: frame.s(frame.low)
            scale: inner.unit
            transformOrigin: Item.TopLeft
            opacity: frame.rowShown
            visible: opacity > 0.01
            sourceComponent: Strip { shell: inner; width: outside.wall }
        }
    }

    // the accent on the hill, under the open page's icon: it comes with the hill
    Shape {
        z: 2
        visible: frame.hasMedia && opacity > 0.003
        opacity: frame.ramp(frame.p, frame.geo.hillFrom, 1) * frame.shell.mainOpacity
        preferredRendererType: Shape.CurveRenderer
        ShapePath {
            id: hillPath
            readonly property var rim: frame.hillLine(frame.p > frame.geo.hillFrom ? frame.shell.edgePts : [], frame.leftWall)
            readonly property vector4d fade: frame.hillFade(rim || [], frame.leftWall)
            readonly property color accent: frame.look.accent
            readonly property color none: Qt.rgba(accent.r, accent.g, accent.b, 0)
            strokeWidth: -1
            // the line's own opacity: both ends run out, the middle is the accent as it is
            fillGradient: LinearGradient {
                x1: hillPath.fade.x; x2: hillPath.fade.y
                GradientStop { position: 0; color: hillPath.none }
                GradientStop { position: hillPath.fade.z; color: hillPath.accent }
                GradientStop { position: hillPath.fade.w; color: hillPath.accent }
                GradientStop { position: 1; color: hillPath.none }
            }
            PathPolyline { path: frame.band(hillPath.rim || [], frame.hillThick) }
        }
    }

    // The line on the hill: along the lower edge, as far to both sides of the open page's icon as the hill reaches and
    // a little on, and never up a corner. `pts` is the path of the 1 device px edge, the line lies on its inner side.
    readonly property real hillThick: Math.round(1.5 * shell.dpr) / shell.dpr
    function hillLine(pts, left) {
        var g = shell.geo, look = shell.look, at = left + (look.tabFirst + look.tabStep * shell.page.place) * g.unit, far = 60 * g.unit
        var a = Math.max(left + g.openCorner, at - far), b = Math.min(left + wall - g.openCorner, at + far)
        var up = (hillThick - 1 / shell.dpr) / 2
        return along(Contour.lowerEdge(pts), a, b).map(function (c) { return Qt.point(c.x, c.y - up) })
    }
    // the part of a path that runs from right to left, from a to b
    function along(pts, a, b) {
        var out = []
        for (var i = 1; i < pts.length; i++) {
            var p = pts[i - 1], q = pts[i], from = Math.max(a, q.x), to = Math.min(b, p.x)
            if (to - from < 0.001) continue
            var y = function (x) { return p.y + (q.y - p.y) * (x - p.x) / (q.x - p.x) }
            if (!out.length) out.push(Qt.point(to, y(to)))
            out.push(Qt.point(from, y(from)))
        }
        return out
    }
    // Where it fades: over 24 px (of the drawing) at each end, and never past the icon it stands under: the left end, the right
    // end, and the parts of the way between them where the full colour starts and stops.
    function hillFade(line, left) {
        if (line.length < 2) return Qt.vector4d(0, 1, 0, 1)
        var a = line[line.length - 1].x, b = line[0].x, u = geo.unit, at = left + (look.tabFirst + look.tabStep * shell.page.place) * u
        return Qt.vector4d(a, b, Math.min(24 * u, Math.max(1, at - a)) / (b - a), 1 - Math.min(24 * u, Math.max(1, b - at)) / (b - a))
    }
    // a line of this thickness as an area: a stroke cannot carry a gradient
    function band(line, thick) {
        var up = [], down = []
        for (var i = 0; i < line.length && line.length > 1; i++) {
            var p = line[Math.max(0, i - 1)], q = line[Math.min(line.length - 1, i + 1)], l = Math.hypot(q.x - p.x, q.y - p.y)
            var nx = (q.y - p.y) / l * thick / 2, ny = (p.x - q.x) / l * thick / 2
            up.push(Qt.point(line[i].x + nx, line[i].y + ny)); down.unshift(Qt.point(line[i].x - nx, line[i].y - ny))
        }
        return up.concat(down)
    }
}
