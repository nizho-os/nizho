// Crest shell: the window logic (states, springs, sizes, masks, input). No colours, sizes or page
// lists here: they come from the look (`Look`, Frame.qml). Springs: `td` = depth of the tide tab
// (0 flat .. tideDepth), `p` = open morph (0 tab .. 1 panel); `page`, `lean` and `playing` are small springs
// of their own. All of them are free of overshoot and may turn round at any moment, and everything drawn is a
// function of them. Hidden = window unmapped.
import QtCore
import QtQuick
import QtQuick.Window
import Qt.labs.folderlistmodel
import "Motion.js" as Motion
import "Contour.js" as Contour

Window {
    id: win
    property string screenName: ""
    readonly property var look: Look
    readonly property var geo: Look.geoFor(Screen.width)   // the look's sizes, for this window's screen
    onGeoChanged: if (wantOpen && !growing) Host.setMask(win, openPoly(), "screen")   // it became another size while open
    readonly property var tm: Look.timing
    readonly property var computer: typeof Computer !== "undefined" ? Computer : null   // computer.cpp
    readonly property var countdown: typeof Countdown !== "undefined" ? Countdown : null   // countdown.cpp
    readonly property var clips: typeof Clips !== "undefined" ? Clips : null   // clips.cpp
    readonly property var projects: typeof Projects !== "undefined" ? Projects : null   // data/projects.cpp
    readonly property var shelf: typeof Shelf !== "undefined" ? Shelf : null   // data/shelf.cpp
    readonly property var host: Host                       // open(): the programs a page may start
    // what is playing (media.cpp); absent in the QML tests
    readonly property var media: typeof Media !== "undefined" ? Media : null
    property bool keyboardUsed: false   // focus rings show only for the keyboard
    property int openPage: 0            // the page that is open, by its place in Look.pages
    property string dropped: ""         // what came of the last files dropped here, until Crest shuts: "added", or Shelf.add's word
    property string dragged: ""         // what is held over Crest now and can be dropped: a file's name, or how many
    property int overControls: 0        // controls under the pointer: resting there does not open the panel
    signal focusFirst()
    // The window's own scale, set by the host. Screen.devicePixelRatio is the output's whole-number
    // scale on Wayland (2 at 150 %), which put the outline on the wrong pixel grid.
    property real dpr: 1
    property real frameS: 1 / 60  // one frame of the screen in use, set by the host: the first step of every move
    property bool always: false   // set by the host: the line at rest (Rest.qml) is the same object as the tab's line
    readonly property bool low: Host.low   // the battery is low
    property bool barShown: false // set by the host: the top bar is above the tab, not a window's edge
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
    // What the pushed tab holds: time, network, sound and battery, or (false) what plays. Chosen at the push.
    property bool glance: false
    property bool barHides: false // set by the host: the top bar of this screen is hidden, and is Nizho's own
    property bool barButton: false // the open panel has "Show top bar"; decided when it opens, so nothing moves away
    property bool barKept: false   // "Show top bar" brought this screen's bar back: the button now says "Hide top bar"
    // That choice is a file until it is taken back or Settings makes another one (host.keepBar), so it is known after a new sign-in.
    FolderListModel {
        folder: StandardPaths.writableLocation(StandardPaths.GenericConfigLocation) + "/nizho-bar"
        nameFilters: ["screen-*-shown-" + win.screenName.replace(/[^A-Za-z0-9_.-]/g, "_")]
        onCountChanged: win.barKept = count > 0
    }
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
    // While Crest is open, on any page, the computer's numbers are read once a second; when it has shut, never.
    readonly property bool shown: wantOpen || p > 0.001
    onShownChanged: { if (computer) computer.watch(shown); if (!shown) dropped = ""; if (projects && !shown) projects.active = false }
    // the chosen projects are read once each time Crest opens, when the first pictures of the opening are out
    onPChanged: if (projects && wantOpen && p > 0.3 && !projects.active) projects.active = true
    // Crest was all open once. The first app icon makes Qt read the whole icon theme, on the thread that draws, so
    // Home asks for one when nothing moves any more; later openings find it read.
    property bool unfolded: false
    onMovingChanged: if (!moving && p >= 1 && !unfolded) Qt.callLater(function () { unfolded = true })
    Component.onDestruction: { if (computer && shown) computer.watch(false); if (projects) projects.active = false }
    property real lastTick: 0     // 0 = first frame of a motion, 1 after it
    property var vel: ({ td: 0, p: 0 })
    property var tw: ({})         // timed-tween state (timing kind "measure")
    readonly property bool measure: tm.kind === "measure"
    readonly property real pc: Math.max(0, Math.min(1, p))
    readonly property real pull: Math.min(1, td / geo.tideDepth)
    readonly property real dEff: (td + tm.leanPx * lean.at * pull) * (1 - pc) + geo.openDepth * pc
    // the tab comes out of a place as wide as the line at rest
    readonly property real halfTab: geo.startHalfW + (geo.tabHalfW - geo.startHalfW) * pull
    // the pointer is on the tab; something plays
    readonly property Spring lean: Spring { seconds: win.tm.smallS; seen: win.mapped && !win.reduced; frameS: win.frameS; slow: win.slow }
    readonly property Spring playing: Spring { to: win.media && win.media.playing ? 1 : 0; seconds: win.tm.smallS; seen: win.mapped; plain: win.reduced; plainMs: win.tm.fadeMs; frameS: win.frameS; slow: win.slow }

    // the frame measure 0..1 (idle .. open) for looks that draw from it; spring overshoot is clamped
    readonly property real m: Math.max(0, Math.min(1, Math.max(geo.tideDepth > 0 ? td / geo.tideDepth : 0, pc)))
    // where the hill is: it follows openPage, and stands there at once when nobody can see it
    readonly property Spring page: Spring {
        to: win.openPage
        seconds: win.tm.pageS || 0.4
        seen: win.mapped && win.p > 0.5
        plain: win.reduced
        frameS: win.frameS
        slow: win.slow
    }
    readonly property var outline: Look.outline("shape", pc, dEff, m, dpr, width / 2, geo, page.place, halfTab)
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
        var c = Look.outline("shape", 1, geo.openDepth, 1, dpr, bnd.open.w / 2, geo, openPage)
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
        if (resting) { resting = false; restTimer.stop() }
        if (mapped || covered) return
        awaitFirst = true; firstTimer.restart()
        mapped = true
    }
    function unmapIfIdle() {
        if (!live && !wantOpen && td < 0.01 && p < 0.001 && !growing) {
            big = false
            if (!Host.idleHidden && !covered) Host.setMask(win, [], "idle")   // masked idle: stays mapped, no input
            else if (always && mapped) {
                // the line stays where it is: this window goes once the small one shows the same line
                resting = true
                Host.setMask(win, [], "rest")
                restTimer.restart()
            } else { mapped = false; Host.released(win) }
        }
    }
    // Is the tab on the screen, in the place of the line at rest? The host shows that line until then.
    readonly property bool out: mapped && !awaitFirst && !resting
    property bool resting: false
    Timer { id: restTimer; interval: 100; onTriggered: if (win.resting) { win.resting = false; win.mapped = false; Host.released(win) } }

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
        glance = !(media && media.live)
        pushed = true
        setLive(true)
        pushTimer.interval = tm.pushStayMs
        pushTimer.restart()
        if (pointer.hovered) hover(true)
    }
    // Does the tab stay when a push is over? With "only while something plays" the music's own tab does.
    function stays() { return !always && !!(media && media.live) }
    function endPush() {
        if (!pushed) return
        pushTimer.stop(); pushOpenTimer.stop()
        pushed = false
        if (stays()) glance = false
        else if (wantOpen) live = false   // the panel closes to nothing
        else setLive(false)
    }
    // The music is over: its tab goes, the one with the time stays as long as it would.
    function musicOver() { if (!glance) endPush() }
    // Another page of the open panel; `by` steps on in the strip, round at its ends.
    function showPage(n) {
        if (!wantOpen || n === openPage || n < 0 || n >= Look.pages.length) return
        openPage = n
        if (!growing) Host.setMask(win, openPoly(), "page")
        Host.log("page", { id: Look.pages[n].id })
    }
    function turnPage(by) {
        var n = Look.pages.length
        if (!wantOpen || n < 2) return false
        showPage((openPage + by + n) % n)
        return true
    }
    function togglePanel(openWhenIdle) {
        if (covered) return
        if (wantOpen) { closePanel(); return }
        if (!live && !openWhenIdle) return
        keyboardUsed = false   // the shortcut opens it; a ring comes with the next Tab or arrow key
        openPanel(true)
    }
    function openPanel(pin) {
        if (covered || wantOpen) return
        // A close still in flight has the window at the open size: there is no resize to wait for, so
        // the morph turns round at once from where it is (the springs keep position and speed).
        if (p < 0.001) { openPage = 0; barButton = barHides || barKept }
        var sized = big && width === bnd.open.w && height === bnd.open.h
        wantOpen = true; pinned = pin
        shrinkTimer.stop()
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
        lean.to = 0
        if (pinned) Host.setKeyboard(win, true)
        content.forceActiveFocus()
        if (pinned) focusFirst()
        if (reduced) {
            crossFade("fade-in", function () { p = pT = 1; vel.p = 0 }, null)
        } else {
            pT = 1
            begin("open")
        }
    }
    function closePanel() {
        if (!wantOpen) return
        if (pushed) { pushed = false; live = stays(); glance = false }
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
            if (pushed) { pushed = false; live = stays(); glance = false; tdT = live ? geo.tideDepth : 0; pushTimer.stop(); pushOpenTimer.stop() }
            resting = false; restTimer.stop(); shrinkTimer.stop(); lean.to = 0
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
    // ---- the line on the bar's lower edge (Rest.qml) ----
    // The pointer rests on it, or has left it. The panel opens as it does for a pointer on the tab.
    function restOnLine(on) {
        if (!on) { if (!pointer.hovered) closeSoon() }
        else if (wantOpen) hoverCloseTimer.stop()
        else openPanel(false)
    }
    function clickOnLine() {
        if (!wantOpen) openPanel(true)
        else pin()
    }
    function pin() {
        if (pinned) return
        pinned = true
        hoverCloseTimer.stop()
        if (!growing) Host.setKeyboard(win, true)   // startOpen() does it when the window has its size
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
    readonly property real span: Math.max(geo.openHalfW - geo.startHalfW, geo.openDepth)   // the longest way any edge has in an opening
    FrameAnimation {
        id: tick
        running: win.moving && !win.xfOn && !win.awaitFirst
        onTriggered: {
            // frameTime is the gap to the previous frame, so a double tick in one frame cannot give dt 0
            var dt = (win.lastTick > 0 ? Math.min(0.033, tick.frameTime) : win.frameS) / win.slow
            win.lastTick = 1
            if (win.measure) {
                // timed tweens: td and p are set elsewhere too, so re-seed a tween whose value was moved
                if (!win.tw.td || win.tw.td.v !== win.td) Motion.tweenSet(win.tw, "td", win.td)
                if (!win.tw.p || win.tw.p.v !== win.p) Motion.tweenSet(win.tw, "p", win.p)
                win.td = Math.max(0, Motion.tween(win.tw, "td", win.tdT, Motion.measureMs(win.tm, "swell"), Motion.measureCurve(win.tm), dt))
                win.p = Motion.tween(win.tw, "p", win.pT, Motion.measureMs(win.tm, win.tw.p.to > win.tw.p.from ? "open" : "close"), Motion.measureCurve(win.tm), dt)
            } else {
                win.td = Math.max(0, Motion.calm(win.vel, "td", win.td, win.tdT, win.tdT > 0 ? win.tm.comeS : win.tm.goS, dt))
                win.p = Motion.calm(win.vel, "p", win.p, win.pT, win.pT > 0 ? win.tm.comeS : win.tm.goS, dt)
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
                    && Math.abs(win.p - win.pT) * win.span < q && Math.abs(win.vel.p) * 0.017 * win.span < q) {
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
    Timer { id: hoverCloseTimer; onTriggered: if (win.wantOpen && !win.pinned) win.closePanel() }

    // The pointer has left a panel that it had opened.
    function closeSoon(more) {
        if (!wantOpen || pinned) return
        hoverCloseTimer.interval = tm.hoverCloseMs + (more || 0)
        hoverCloseTimer.restart()
    }

    // Without a pointer on it the pushed tab goes back after a while; with one, when it leaves.
    Timer { id: pushTimer; onTriggered: win.endPush() }
    // The pointer that stays on the pushed tab opens the panel.
    Timer {
        id: pushOpenTimer
        interval: win.tm.pushOpenMs
        onTriggered: if (win.pushed && !win.wantOpen && !win.covered && win.overControls === 0 && pointer.hovered && !tabArea.pressed) win.openPanel(false)
    }

    // The pointer on the tab makes it a little deeper at once, and the larger window is asked for then, not
    // only when the panel opens.
    function near(over) {
        if (wantOpen || reduced) return
        lean.to = over ? 1 : 0
        if (over && live && !covered && !moving && !big) { big = true; Host.setMask(win, tidePoly(), "near") }
        shrinkTimer.running = !over && big
    }
    Timer {
        id: shrinkTimer
        interval: 500
        onTriggered: if (!win.wantOpen && !win.growing && !win.moving && win.p < 0.001 && win.big) { win.big = false; Host.setMask(win, win.live ? win.tidePoly() : [], "compact") }
    }
    function hover(over) {
        if (pushed && !wantOpen) {
            if (over) { pushTimer.stop(); pushOpenTimer.restart() }
            else { pushOpenTimer.stop(); pushTimer.interval = tm.hoverCloseMs; pushTimer.restart() }
            return
        }
        near(over)
        if (over) {
            hoverCloseTimer.stop()
            if (win.live && !win.wantOpen && !win.covered && win.overControls === 0) hoverOpenTimer.restart()
        } else {
            hoverOpenTimer.stop()
            // up onto the line on the bar: time enough for a rest there, which keeps the panel open
            closeSoon(barShown && pointer.point.position.y < 48 ? tm.hoverOpenMs : 0)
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
            var keys = [Qt.Key_Tab, Qt.Key_Backtab, Qt.Key_Left, Qt.Key_Right, Qt.Key_Up, Qt.Key_Down]
            if (keys.indexOf(e.key) >= 0) win.keyboardUsed = true
            if ((e.key === Qt.Key_Tab || e.key === Qt.Key_Backtab) && (e.modifiers & Qt.ControlModifier)
                    && win.turnPage(e.key === Qt.Key_Tab ? 1 : -1)) { focusFirst(); e.accepted = true; return }
            e.accepted = false
        }
        // over the whole outline, the controls on it included
        HoverHandler { id: pointer; onHoveredChanged: win.hover(hovered) }

        // under the look's controls: a click anywhere else on the outline opens or pins
        MouseArea {
            id: tabArea
            anchors.fill: parent
            onClicked: {
                Host.log("click", { x: mouseX, y: mouseY, open: win.wantOpen })
                win.keyboardUsed = false
                if (!win.wantOpen) { if (win.live) win.openPanel(true) }
                else win.pin()
            }
        }

        Loader {
            id: frameLoader
            anchors.fill: parent
            Component.onCompleted: setSource(Host.frameUrl, { shell: win })
        }
        // Files dragged here open the panel and are kept for Files and Home. Where they could not be shown they
        // are not taken, and the pointer says so.
        DropArea {
            id: drops
            readonly property int files: Look.pages.findIndex(function (p) { return p.id === "files" })
            readonly property bool can: !!win.shelf && !win.covered && !(win.media && win.media.hidden) && (files >= 0)
            anchors.fill: parent
            keys: ["text/uri-list"]
            // the name of a file is shown, never followed: cleaned like any other text from outside
            function called(urls) {
                if (urls.length !== 1) return urls.length + " files"
                var n = urls[0].toString().replace(/\/+$/, "").split("/").pop()
                try { n = decodeURIComponent(n) } catch (e) { }
                return n.replace(/[\u0000-\u001f\u007f-\u009f\u00ad\u061c\u115f\u1160\u200b\u200e\u200f\u2028-\u202e\u2060-\u206f\u2800\u3164\ufeff\uffa0\ufff9-\ufffc]/g, " ").trim().slice(0, 200) || "1 file"
            }
            onEntered: (d) => { d.accepted = can; if (can) { win.dragged = called(d.urls); hoverCloseTimer.stop(); if (!win.wantOpen) hoverOpenTimer.restart() } }
            onExited: { win.dragged = ""; hoverOpenTimer.stop(); win.closeSoon() }
            onDropped: (d) => {
                if (!can) { d.accepted = false; return }
                hoverOpenTimer.stop()
                if (!win.wantOpen) win.openPanel(false)
                win.dragged = ""
                win.dropped = win.shelf.add(d.urls) || "added"
                Host.log("drop", { count: d.urls.length, open: win.wantOpen, said: win.dropped })
                // moved would let the other program delete its file: Crest keeps only the place
                d.accept(Qt.CopyAction)
                if (files >= 0) win.showPage(files)
                if (!pointer.hovered) win.closeSoon()
            }
        }
    }
}
