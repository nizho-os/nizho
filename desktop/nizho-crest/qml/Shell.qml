// Crest shell: the window logic (states, springs, sizes, masks, input). No colours, sizes or page
// lists here: they come from the look (`Look`, Frame.qml). Springs: `td` = depth of the tide tab
// (0 flat .. tideDepth), `p` = open morph (0 tab .. 1 panel). Hidden = window unmapped.
import QtQuick
import QtQuick.Window
import "Motion.js" as Motion
import "Contour.js" as Contour

Window {
    id: win
    property string screenName: ""
    readonly property var look: Look
    readonly property var geo: Look.geoFor(Screen.width)   // the look's sizes, for this window's screen
    readonly property var tm: Look.timing
    // what is playing (media.cpp); absent in the QML tests
    readonly property var media: typeof Media !== "undefined" ? Media : null
    property bool keyboardUsed: false   // focus rings show only for the keyboard
    property int overControls: 0        // controls under the pointer: resting there does not open the panel
    signal focusFirst()
    // The window's own scale, set by the host. Screen.devicePixelRatio is the output's whole-number
    // scale on Wayland (2 at 150 %), which put the outline on the wrong pixel grid.
    property real dpr: 1
    // window sizes: the look's bounds on whole device pixels at this scale
    readonly property var bnd: Contour.fit(Look.bounds(geo), dpr)
    readonly property bool reduced: Host.reduced
    readonly property real slow: Host.slow

    // state
    property bool live: false
    property bool wantOpen: false
    property bool pinned: false
    property bool covered: false
    property bool pushed: false   // Rest=always: the tab is out because of a push, and goes back by itself
    property int dots: 0          // so many dots hang over the middle of the tab (camera, microphone, screen)
    property bool mapped: false
    property bool big: false
    property bool moving: false
    property bool growing: false
    property string label: ""
    property real td: 0
    property real p: 0
    property real tdT: 0
    property real pT: 0
    property real xf: 1           // reduced-motion cross-fade progress, 0 old .. 1 new
    property bool xfOn: false     // an old shape is still drawn
    property var oldFace: facePts   // first value only; crossFade() assigns snapshots
    property var oldEdge: edgePts
    property int oldSize: 0       // 0 nothing, 1 tab, 2 panel
    property real lastTick: 0     // 0 = first frame of a motion, 1 after it
    property var vel: ({ td: 0, p: 0 })
    property var tw: ({})         // timed-tween state (timing kind "measure")
    readonly property bool measure: tm.kind === "measure"
    readonly property real pc: Math.max(0, Math.min(1, p))
    readonly property real dEff: td * (1 - pc) + geo.openDepth * pc

    // the frame measure 0..1 (idle .. open) for looks that draw from it; spring overshoot is clamped
    readonly property real m: Math.max(0, Math.min(1, Math.max(geo.tideDepth > 0 ? td / geo.tideDepth : 0, pc)))
    readonly property var outline: Look.outline("shape", pc, dEff, m, dpr, width / 2, geo)
    readonly property var facePts: toPoints(outline.points)
    // the 1 device px edge lies inside the face: its path is the outline moved in by half a device pixel
    readonly property var edgePts: toPoints(Contour.inset(outline.points, 1 / dpr))
    readonly property int mainSize: pc > 0.5 ? 2 : (td > 0.01 ? 1 : 0)
    // Cross-fade: the bigger shape carries the fade, the smaller one stays whole under or over it, so the
    // overlap never thins out (the tab lies inside the panel and both faces are one colour).
    readonly property real mainOpacity: !xfOn ? 1 : (mainSize >= oldSize ? xf : 1)
    readonly property real oldOpacity: !xfOn ? 0 : (oldSize > mainSize ? 1 - xf : 1)
    readonly property bool oldOnTop: xfOn && oldSize > mainSize
    property string outlineSig: ""   // trace only: the outline of the last tick
    function toPoints(pts) {
        var a = []
        for (var i = 0; i < pts.length; i++) a.push(Qt.point(pts[i].x, pts[i].y))
        return a
    }

    visible: mapped
    color: "transparent"
    title: "Crest"
    width: (big || Host.fixedSizing) ? bnd.open.w : bnd.compact.w
    height: (big || Host.fixedSizing) ? bnd.open.h : bnd.compact.h

    // ---- masks ----
    function tidePoly() {
        var cx = ((big || Host.fixedSizing) ? bnd.open.w : bnd.compact.w) / 2
        var c = Look.outline("tab", 0, geo.tideDepth, 0, dpr, cx, geo)
        var a = []
        for (var i = 0; i < c.points.length; i++) a.push(Qt.point(c.points[i].x, c.points[i].y))
        return a
    }
    function openPoly() {
        var c = Look.outline("shape", 1, geo.openDepth, 1, dpr, bnd.open.w / 2, geo)
        var a = []
        for (var i = 0; i < c.points.length; i++) a.push(Qt.point(c.points[i].x, c.points[i].y))
        return a
    }

    // ---- motion bookkeeping: every begin has exactly one frames event (settled or interrupted) ----
    function begin(name) {
        if (moving) Host.endMotion(win, label, "interrupted")
        if (!moving) lastTick = 0
        else { Host.log("retarget", { vtd: vel.td, vp: vel.p, to: name }); retargetLog = true }
        label = name
        Host.beginMotion(win, name)
        moving = true
    }
    function finish(reason) {
        if (!moving) return
        moving = false
        Host.endMotion(win, label, reason)
    }
    function map() {
        if (mapped || covered) return
        awaitFirst = true; firstTimer.restart()
        mapped = true
    }
    function unmapIfIdle() {
        if (!live && !wantOpen && td < 0.01 && p < 0.001 && !growing) {
            big = false
            if (!Host.idleHidden && !covered) Host.setMask(win, [], "idle")   // masked idle: stays mapped, no input
            else { mapped = false; Host.released(win) }
        }
    }

    // ---- public operations ----
    function setLive(on) {
        if (on === live) return
        live = on
        if (covered) { td = on ? geo.tideDepth : 0; tdT = td; return }
        // An open panel stays where it is (it may be the reason the music paused); only the shape it
        // closes to changes. A close or ebb in flight keeps its name, or it would never be finished.
        if (wantOpen) { if (on) map(); td = tdT = on ? geo.tideDepth : 0; vel.td = 0; return }
        if (on && moving && label === "close") { tdT = geo.tideDepth; return }
        if (on) {
            map()
            if (reduced) {
                crossFade("fade-in", function () { td = tdT = geo.tideDepth; vel.td = 0; Host.setMask(win, tidePoly(), "tab") }, null)
            } else {
                tdT = geo.tideDepth
                Host.setMask(win, tidePoly(), "before-swell")
                begin("swell")
            }
        } else {
            if (moving && label === "close") { tdT = 0; return }
            if (reduced) crossFade("fade-out", function () { td = tdT = 0; vel.td = 0; Host.setMask(win, [], "idle") }, function () { unmapIfIdle() })
            else { tdT = 0; begin("ebb") }
        }
    }
    // The pointer pushed against the top edge above this tab.
    function push() {
        if (covered || wantOpen) return
        pushed = true
        setLive(true)
        pushTimer.interval = tm.pushStayMs
        pushTimer.restart()
    }
    function endPush() {
        if (!pushed) return
        pushTimer.stop()
        pushed = false
        if (wantOpen) live = false   // the panel closes to nothing
        else setLive(false)
    }
    function togglePanel(openWhenIdle) {
        if (covered) return
        if (wantOpen) { closePanel(); return }
        if (!live && !openWhenIdle) return
        keyboardUsed = true   // the shortcut
        openPanel(true)
    }
    function openPanel(pin) {
        if (covered || wantOpen) return
        // A close still in flight has the window at the open size: there is no resize to wait for, so
        // the morph turns round at once from where it is (the springs keep position and speed).
        var sized = big && width === bnd.open.w && height === bnd.open.h
        wantOpen = true; pinned = pin
        if (media) media.refreshPosition()
        map()
        growing = true
        big = true
        Host.setMask(win, live ? tidePoly() : [], "grow")
        if (sized) startOpen()
        else if (Host.fixedSizing) Qt.callLater(startOpen)
        else growTimer.restart()
    }
    function checkGrow() {
        if (growing && width === bnd.open.w && height === bnd.open.h) Qt.callLater(startOpen)
    }
    function startOpen() {
        if (!growing) return
        growing = false
        growTimer.stop()
        Host.setMask(win, openPoly(), "before-open")
        if (pinned) Host.setKeyboard(win, true)
        content.forceActiveFocus()
        if (pinned && keyboardUsed) focusFirst()
        if (reduced) {
            crossFade("fade-in", function () { p = pT = 1; vel.p = 0 }, null)
        } else {
            pT = 1
            begin("open")
        }
    }
    function closePanel() {
        if (!wantOpen) return
        if (pushed) { pushed = false; live = false }
        wantOpen = false; pinned = false
        hoverOpenTimer.stop(); hoverCloseTimer.stop(); pushTimer.stop()
        if (growing) { growing = false; growTimer.stop(); p = pT = 0; settleClosed(); return }
        Host.setKeyboard(win, false)
        tdT = live ? geo.tideDepth : 0
        if (reduced) {
            crossFade("fade-out", function () { p = pT = 0; vel.p = 0; td = tdT; Host.setMask(win, live ? tidePoly() : [], "closing") }, function () { settleClosed() })
        } else {
            pT = 0
            begin("close")
        }
    }
    function settleClosed() {
        Host.setMask(win, live ? tidePoly() : [], "after-close")
        big = false
        if (live) Host.setMask(win, tidePoly(), "compact")
        unmapIfIdle()
    }
    function setCovered(c) {
        if (c === covered) return
        covered = c
        if (c) {
            if (pushed) { pushed = false; live = false; tdT = 0; pushTimer.stop() }
            finish("covered")
            xfA.stop(); xfOn = false; xf = 1
            if (wantOpen || growing) { Host.setKeyboard(win, false) }
            wantOpen = false; pinned = false; growing = false
            p = pT = 0; vel.p = 0; td = tdT; vel.td = 0
            big = false; mapped = false
        } else if (live) {
            td = tdT = geo.tideDepth
            mapped = true
            Host.setMask(win, tidePoly(), "uncovered")
        } else if (!Host.idleHidden) {
            mapped = true
            Host.setMask(win, [], "idle")
        }
    }
    function growOnly() { big = true; Host.setMask(win, tidePoly(), "grow-only") }

    // ---- reduced motion: cross-fade between the old and the new shape, both drawn, no morph ----
    property var xfThen: null
    function crossFade(name, apply, then) {
        if (xfA.running || xfOn) { xfA.stop(); xfOn = false; finish("interrupted") }
        oldFace = facePts; oldEdge = edgePts; oldSize = mainSize
        apply()
        xfThen = then
        xf = 0; xfOn = true
        begin(name)
        xfA.from = 0; xfA.to = 1
        xfA.duration = tm.fadeMs * slow
        if (Host.fadeHoldAt >= 0) { xf = Host.fadeHoldAt; Host.log("fadeHeld", { x: xf }); return }   // test hook
        xfA.start()
    }
    function fadeSeek(x) { if (xfOn && !xfA.running) { xf = x; Host.log("fadeSeek", { x: x }) } }   // test hook, only while held
    function fadeResume() {
        if (!xfOn || xfA.running) return
        xfA.from = xf; xfA.to = 1
        xfA.duration = tm.fadeMs * slow * (1 - xf)
        xfA.start()
    }
    NumberAnimation {
        id: xfA
        target: win
        property: "xf"
        onFinished: {
            win.xf = 1; win.xfOn = false
            win.finish("settled")
            var f = win.xfThen; win.xfThen = null
            if (f) f()
            else win.unmapIfIdle()
        }
    }

    // ---- springs: run only while something moves ----
    FrameAnimation {
        id: tick
        running: win.moving && !win.xfOn && !win.awaitFirst
        onTriggered: {
            // frameTime is the gap to the previous frame, so a double tick in one frame cannot give dt 0
            var dt = (win.lastTick > 0 ? Math.min(0.033, tick.frameTime) : 1 / 60) / win.slow
            win.lastTick = 1
            if (win.measure) {
                // timed tweens: td and p are set elsewhere too, so re-seed a tween whose value was moved
                if (!win.tw.td || win.tw.td.v !== win.td) Motion.tweenSet(win.tw, "td", win.td)
                if (!win.tw.p || win.tw.p.v !== win.p) Motion.tweenSet(win.tw, "p", win.p)
                win.td = Math.max(0, Motion.tween(win.tw, "td", win.tdT, Motion.measureMs(win.tm, "swell"), Motion.measureCurve(win.tm), dt))
                win.p = Motion.tween(win.tw, "p", win.pT, Motion.measureMs(win.tm, win.tw.p.to > win.tw.p.from ? "open" : "close"), Motion.measureCurve(win.tm), dt)
            } else {
                win.td = Math.max(0, Motion.spring(win.vel, "td", win.td, win.tdT, win.tm.swellK, win.tm.swellRatio, dt))
                win.p = Motion.spring(win.vel, "p", win.p, win.pT, win.tm.openK, win.tm.openRatio, dt)
            }
            if (win.retargetLog) { win.retargetLog = false; Host.log("afterRetarget", { vtd: win.vel.td, vp: win.vel.p, td: win.td, p: win.p }) }
            if (Host.trace) {
                Host.traceFrame(win.td, win.p, win.vel.td, win.vel.p)
                // Walls and depth move in whole device pixels, so late in a spring several ticks give the
                // same outline and no frame is presented for them. Those waits are not slow frames: the
                // host is told, and leaves them out of the frame times.
                var sig = JSON.stringify(win.outline.points)
                if (sig === win.outlineSig) Host.still(win)
                else win.outlineSig = sig
            }
            // settled once the move is below a quarter device pixel and a frame of the current speed is too
            var q = 0.25 / win.dpr
            var tweensDone = !win.measure || (Motion.tweenDone(win.tw, "td", Motion.measureMs(win.tm, "swell"))
                && Motion.tweenDone(win.tw, "p", Motion.measureMs(win.tm, win.tw.p.to > win.tw.p.from ? "open" : "close")))
            if (tweensDone && Math.abs(win.td - win.tdT) < q && Math.abs(win.vel.td) * 0.017 < q
                    && Math.abs(win.p - win.pT) * win.geo.openDepth < q && Math.abs(win.vel.p) * 0.017 * win.geo.openDepth < q) {
                win.td = win.tdT; win.p = win.pT; win.vel.td = 0; win.vel.p = 0
                var was = win.label
                win.finish("settled")
                if (was === "close") win.settleClosed()
                else if (was === "ebb") win.unmapIfIdle()
            }
        }
    }
    Timer { id: growTimer; interval: 300; onTriggered: win.startOpen() }
    // called by the host once the layer-shell properties are set
    function start() {
        if (covered) return
        if (!Host.idleHidden) { mapped = true; Host.setMask(win, [], "idle") }
        else if (Host.prewarm) { prewarming = true; Host.setMask(win, [], "prewarm"); mapped = true }
    }
    property bool retargetLog: false
    property bool prewarming: false
    // The spring clock starts at the first frame the compositor got after a fresh map, so a late first
    // frame (window creation) cannot turn into one big time step.
    property bool awaitFirst: false
    onFrameSwapped: {
        if (prewarming) { prewarming = false; mapped = false; Host.log("prewarmed", {}) }
        if (awaitFirst) { awaitFirst = false; lastTick = 0 }
    }
    Timer { id: firstTimer; interval: 400; onTriggered: win.awaitFirst = false }
    onWidthChanged: checkGrow()
    onHeightChanged: checkGrow()
    onActiveChanged: {
        Host.log("activeChanged", { screen: screenName, active: active })
        if (!active && pinned && wantOpen) closePanel()
    }

    // ---- input ----
    Timer { id: hoverOpenTimer; interval: win.tm.hoverOpenMs; onTriggered: if (win.live && !win.wantOpen) win.openPanel(false) }
    Timer { id: hoverCloseTimer; interval: win.tm.hoverCloseMs; onTriggered: if (win.wantOpen && !win.pinned) win.closePanel() }

    // Without a pointer on it the pushed tab goes back after a while; with one, when it leaves. Resting on
    // it does not open the panel: after a push the pointer is there already.
    Timer { id: pushTimer; onTriggered: win.endPush() }

    function hover(over) {
        if (pushed && !wantOpen) {
            if (over) pushTimer.stop()
            else { pushTimer.interval = tm.hoverCloseMs; pushTimer.restart() }
            return
        }
        if (over) {
            hoverCloseTimer.stop()
            if (win.live && !win.wantOpen && !win.covered && win.overControls === 0) hoverOpenTimer.restart()
        } else {
            hoverOpenTimer.stop()
            if (win.wantOpen && !win.pinned) hoverCloseTimer.restart()
        }
    }
    onOverControlsChanged: {
        if (overControls > 0) hoverOpenTimer.stop()
        else if (pointer.hovered) hover(true)
    }

    Item {
        id: content
        anchors.fill: parent
        focus: true
        Keys.onEscapePressed: { Host.log("esc", {}); win.closePanel() }
        Keys.onPressed: (e) => {
            if (Host.trace) Host.log("key", { key: e.key })
            if (e.key === Qt.Key_Tab || e.key === Qt.Key_Backtab) win.keyboardUsed = true
            e.accepted = false
        }
        // over the whole outline, the controls on it included
        HoverHandler { id: pointer; onHoveredChanged: win.hover(hovered) }

        // under the look's controls: a click anywhere else on the outline opens or pins
        MouseArea {
            anchors.fill: parent
            onClicked: {
                Host.log("click", { x: mouseX, y: mouseY, open: win.wantOpen })
                win.keyboardUsed = false
                if (!win.wantOpen) { if (win.live) win.openPanel(true) }
                else if (!win.pinned) { win.pinned = true; hoverCloseTimer.stop(); Host.setKeyboard(win, true) }
            }
        }

        Loader {
            id: frameLoader
            anchors.fill: parent
            Component.onCompleted: setSource(Host.frameUrl, { shell: win })
        }
        DropArea {
            anchors.fill: parent
            keys: ["text/uri-list"]
            onDropped: (d) => { if (Host.trace) Host.log("drop", { count: d.urls.length, open: win.wantOpen }); d.accept() }
        }
    }
}
