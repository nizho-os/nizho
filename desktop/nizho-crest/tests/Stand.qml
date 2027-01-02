import QtQuick
import "../qml"
import "../qml/Contour.js" as C

// Stands in for Shell.qml in the tests of the look: the same names, set by hand.
QtObject {
    id: shell
    property var look
    property var media
    property real room: 2560          // how wide the screen is
    property bool inside: false       // stands in for PageShell.qml: the sizes a page sees
    readonly property var geo: inside ? look.geoFor(room).page : look.geoFor(room)
    readonly property var win: shell
    readonly property bool small: false
    property real dpr: 1
    property real frameS: 1 / 60
    property real slow: 1
    property bool reduced: false
    property bool always: false
    property bool barShown: false
    property bool mapped: true
    property bool resting: false
    property bool glance: false
    property bool low: false
    property bool wantOpen: false
    property bool keyboardUsed: false
    property int overControls: 0
    property int dots: 0
    property int openPage: 0
    property bool barButton: false
    property bool barKept: false
    property var countdown: null
    property var clips: null
    property var shelf: null
    property var projects: null
    property var wallpaper: null
    property var computer: null
    property real td: 0
    property real p: 0
    readonly property real pull: Math.min(1, td / geo.tideDepth)
    readonly property real dEff: (td + look.timing.leanPx * lean.at * pull) * (1 - p) + geo.openDepth * p
    readonly property real halfTab: geo.startHalfW + (geo.tabHalfW - geo.startHalfW) * pull
    property bool xfOn: false
    property real mainOpacity: 1
    property real oldOpacity: 0
    property bool oldOnTop: false
    property real middle: 474
    readonly property var outline: look.outline("shape", p, dEff, 1, dpr, middle, geo, page.place, halfTab)
    readonly property var facePts: toPoints(outline.points)
    readonly property var edgePts: toPoints(C.inset(outline.points, 1 / dpr))
    property var oldFace: facePts
    property var oldEdge: edgePts
    property Spring page: Spring { to: shell.openPage; seen: false }
    property Spring lean: Spring { seen: false }
    property Spring playing: Spring { to: shell.media && shell.media.playing ? 1 : 0; seen: false }
    property var host: ({ homeClipboard: false, open: function (w) { shell.calls.push("open " + w) }, keepBar: function (w, on) { shell.calls.push("keepBar " + on) } })
    property var calls: []
    property string dropped: ""
    property string dragged: ""
    signal focusFirst()
    function showPage(n) { if (n >= 0 && n < look.pages.length) openPage = n }
    function closePanel() { calls.push("close") }
    function toPoints(pts) { return pts.map(function (q) { return Qt.point(q.x, q.y) }) }
    function open() { td = geo.tideDepth; p = 1; wantOpen = true }
    function tab() { td = geo.tideDepth; p = 0; wantOpen = false }
}
