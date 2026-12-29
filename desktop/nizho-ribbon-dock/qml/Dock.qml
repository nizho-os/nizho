// One dock window per screen: a layer-shell surface at the bottom edge, drawn by RibbonSurface.
import QtQuick
import QtQuick.Window
import Nizho.Ribbon
import org.kde.taskmanager as TaskManager
import "looks/nizho/palette.js" as Palette
import "Ribbon.js" as Ribbon
import "Motion.js" as Motion
import "Launcher.js" as Launcher

Window {
    id: win
    property string screenName: ""
    // The window's own pixel ratio (fractional scales included), set by the host; QScreen only knows whole scales.
    property real dpr: 1
    // Default size 1.0; 0.8 on screens 800 px tall or less (Host.zOverride is a test hook).
    readonly property real wantedSize: Host.zOverride > 0 ? Host.zOverride : (screen && screen.height <= 800 ? 0.8 : 1.0)
    // Position: Centre or Left (the mark end at a 24 px side gap), from the dock's config
    readonly property bool leftPosition: Host.position === "left"
    readonly property bool trashOn: Host.trash
    readonly property bool trashFull: Host.trashFull
    readonly property int slotCount: Math.max(taskView.count, 0)
    // How the apps fit: the icons shrink to a floor, past it the strip scrolls and the pill keeps its widest length (Ribbon.plan)
    readonly property var strip: Ribbon.plan(wantedSize, screen ? screen.width : 1280, slotCount, leftPosition, trashOn, cellCount)
    readonly property real sizeFactor: strip.z
    readonly property bool scrolling: strip.scroll
    property int scrollIdx: 0
    readonly property int scrollMax: Ribbon.scrollMax(built.c, strip)
    onScrollMaxChanged: if (scrollIdx > scrollMax) scrollIdx = scrollMax
    readonly property var view: Ribbon.scrollView(built.c, strip, lay, scrollIdx, capW)
    // the strip slides for 200 ms to a new position (it can be interrupted); with reduced motion it jumps
    property real slideX: view.off
    Behavior on slideX { enabled: !Host.reducedMotion && win.visible; NumberAnimation { duration: Motion.SCROLL_MS; easing.type: Easing.OutCubic } }
    readonly property real stripX: Math.round(slideX * dpr) / dpr
    readonly property int hiddenLeft: Math.max(0, view.first)
    readonly property int hiddenRight: view.last < 0 ? 0 : Math.max(0, slotCount - 1 - view.last)
    function scrollTo(j) { var n = Math.max(0, Math.min(scrollMax, j)); if (n !== scrollIdx) { scrollIdx = n; Host.log("scroll", { "idx": n, "max": scrollMax, "first": view.first, "last": view.last }) } }
    function scrollBy(d) { scrollTo(scrollIdx + d) }
    function scrollPage(d) { scrollBy(d * Math.max(1, view.last - view.first)) }   // the apps that show, less one
    function whole(i) { return !scrolling || (i >= view.first && i <= view.last) }
    function showApp(i) { while (scrolling && i < view.first && scrollIdx > 0) scrollBy(-1); while (scrolling && i > view.last && scrollIdx < scrollMax) scrollBy(1) }
    // one step for each 120 units of wheel travel, so a touchpad's small deltas add up instead of racing
    property real wheelSum: 0
    function wheelStep(delta) {
        if (delta === 0) return 0
        if (wheelSum * delta < 0) wheelSum = 0
        wheelSum += delta
        var n = wheelSum > 0 ? Math.floor(wheelSum / 120) : Math.ceil(wheelSum / 120)
        wheelSum -= n * 120
        return -n
    }
    readonly property var pal: Palette.accented(Host.theme === "light" ? Palette.L : Palette.D, Host.accent)
    // The dock sits at the bottom of a window of a fixed height (see Ribbon.dockHeight).
    readonly property int dockH: Ribbon.dockHeight(wantedSize)
    readonly property var built: Ribbon.build(sizeFactor, dpr, width, height, 0, slotCount, leftPosition, trashOn, cellCount, strip)
    readonly property var lay: built.layout

    width: screen ? screen.width : 1280
    height: dockH
    color: "transparent"
    flags: Qt.FramelessWindowHint

    function start() { visible = true }

    // Test hook: start the pinned app with this id through the model (requestNewInstance).
    function launchHook(appId) {
        for (var i = 0; i < taskView.count; ++i) {
            if (taskView.itemAt(i) && taskView.itemAt(i).appId === appId) {
                tasksModel.requestNewInstance(tasksModel.makeModelIndex(i))
                return true
            }
        }
        return false
    }

    // Test hook: reference points (window coordinates, whole px) outside the outline but inside the window,
    // and inside it, for the click test. Not used at run time.
    function probes() {
        var c = built.c
        function P(rx, ry) { return [Math.round(c.X(rx)), Math.round(c.Yf(ry))] }
        function R(rx, ry) { return [Math.round(c.XS(rx)), Math.round(c.Yf(ry))] }   // right of the hill: moves with the slot count
        // the fourth outside point is the window's top right corner: beyond the right end at any slot count
        var slots = []
        for (var i = Math.max(0, view.first); i <= view.last; ++i) slots.push([Math.round(lay.appCx[i] - view.off), Math.round(lay.cy)])
        return { outside: [P(535, 470), R(1000, 408), P(612, 408), [Math.round(width - 6), 5]], inside: [P(800, 443), P(628, 440)], slots: slots, mark: [[Math.round(markCx), Math.round(markCy)]], grid: [[Math.round(lay.gridCx), Math.round(lay.cy)]], trash: trashOn ? [[Math.round(lay.trashCx), Math.round(lay.cy)]] : [], cap: scrolling ? [[Math.round(lay.pill[0] + capW / 2), Math.round(lay.cy)], [Math.round(lay.pill[2] - capW / 2), Math.round(lay.cy)]] : [], cell: lay.cells.slice(0, Math.max(cellCount, 1)).map(function (c) { return [Math.round(c[0] + c[2] / 2), Math.round(c[1] + c[3] / 2)] }) }
    }

    function publish() {
        if (hiddenState && hideT >= 0.999) Host.setMaskStrip(win, "hidden")
        else Host.setMaskPath(win, Ribbon.painterRows(built.outline), "built")
        Host.log("buffer", { "screen": screenName, "dpr": dpr, "z": sizeFactor, "logicalW": width, "logicalH": height,
                             "bufferW": Math.ceil(width * dpr - 1e-6), "bufferH": Math.ceil(height * dpr - 1e-6),
                             "wholeH": Math.abs(height * dpr - Math.round(height * dpr)) < 1e-6 })
    }
    onBuiltChanged: { publish(); noteCount() }

    // ---- re-centre on a new app count: the new layout is drawn at once, and the finished scene starts where the old one was
    // and slides to its place (Quick, 200 ms, interruptible: a new count picks up from the current position and speed).
    // With reduced motion, or in the Left position (it does not re-centre), it just jumps.
    property int lastCount: -1
    property real lastFirstX: 0
    Spring { id: recentre; target: 0; preset: Motion.QUICK; eps: 0.05 }
    readonly property real recentreX: recentre.value
    function noteCount() {
        var mb = built.layout.markBox, fx = mb[0] + mb[2] / 2
        if (lastCount >= 0 && lastCount !== slotCount && !leftPosition && !Host.reducedMotion) {
            var carried = recentre.value   // an unfinished slide is carried over, so a retarget keeps its place
            recentre.jump(lastFirstX - fx + carried)
            recentre.target = 0
            Host.log("recentre", { "from": lastCount, "to": slotCount, "dx": lastFirstX - fx })
        }
        lastCount = slotCount; lastFirstX = fx
    }
    Component.onCompleted: { publish(); fillFake() }

    RibbonSurface {
        anchors.fill: parent
        dpr: win.dpr
        stroke: win.built.layout.stroke
        surf: win.pal.surf
        edge: win.pal.edge
        lobeColor: win.pal.lobe
        foldColor: win.pal.fold
        pillColor: win.pal.pill
        pillEdge: win.pal.pilledge
        outline: Ribbon.painterRows(win.built.outline)
        lobe: Ribbon.painterRows(win.built.lobe)
        fold: Ribbon.painterRows(win.built.fold)
        pillShape: Ribbon.painterRows(win.built.pillShape)
        pillRim: Ribbon.painterRows(win.built.pillRim)
        caps: win.capPlates
    }

    // ---- workspaces: up to three cells from KDE's virtual desktops (none with one desktop); the current one is green with a dot
    readonly property int deskCount: desktopInfo.numberOfDesktops
    readonly property int deskCurrent: Math.max(0, desktopInfo.desktopIds.indexOf(desktopInfo.currentDesktop))
    readonly property int cellCount: deskCount >= 2 ? Math.min(3, deskCount) : 0
    // with more than three desktops the three cells show a window of them around the current one
    readonly property int cellFirst: deskCount <= 3 ? 0 : Math.max(0, Math.min(deskCount - 3, deskCurrent - 1))
    function mixHex(a, b, k) {
        var pa = [1, 3, 5].map(function (i) { return parseInt(a.substr(i, 2), 16) }), pb = [1, 3, 5].map(function (i) { return parseInt(b.substr(i, 2), 16) })
        return "#" + pa.map(function (x, i) { var v = Math.round(x + (pb[i] - x) * k); return (v < 16 ? "0" : "") + v.toString(16) }).join("").toUpperCase()
    }
    Repeater {
        id: cellView
        model: win.cellCount
        delegate: Item {
            z: 5   // above the marks surface that paints the cells
            required property int index
            readonly property int desk: win.cellFirst + index
            readonly property bool current: win.deskCurrent === desk
            // the green cross-fades over 200 ms (not a spring): from the old cell to the new
            property real k: current ? 1 : 0
            Behavior on k { enabled: !Host.reducedMotion; NumberAnimation { duration: Motion.CROSSFADE_MS } }
            onKChanged: win.collect()
            // the number of a cell that is not current, above the marks surface that paints the cell
            Text {
                readonly property var c: win.lay.cells[index]
                z: 5
                x: c[0]; y: c[1]; width: c[2]; height: c[3]
                horizontalAlignment: Text.AlignHCenter; verticalAlignment: Text.AlignVCenter
                text: String(parent.desk + 1)
                color: win.pal.ink
                font.pixelSize: Math.round(16 * win.sizeFactor); font.weight: Font.DemiBold
                opacity: 1 - Math.max(0, Math.min(1, (parent.k - 0.5) * 2))
                visible: opacity > 0
            }
        }
    }
    function cellRows() {
        var rows = []
        for (var i = 0; i < cellCount; ++i) {
            var c = lay.cells[i], o = cellView.itemAt(i), k = o ? o.k : 0, rr = lay.cellRadius
            rows.push([c[0], c[1], c[2], c[3], rr, mixHex(pal.celledge, pal.curedge, k)])
            rows.push([c[0] + 1, c[1] + 1, c[2] - 2, c[3] - 2, rr - 1, mixHex(pal.cell, pal.cur, k)])
            if (k > 0.5) {   // the dot of the current cell (the others show their number)
                var ds = Math.round(8 * sizeFactor), dx = Math.floor(((c[2] - ds) * dpr) / 2) / dpr, dy = Math.floor(((c[3] - ds) * dpr) / 2) / dpr
                rows.push([c[0] + dx, c[1] + dy, ds, ds, ds / 2, pal.ink])
            }
        }
        return rows
    }
    Timer { id: wsGrab; interval: 400; onTriggered: Host.grabWhen(win, "workspace-" + (deskCurrent + 1)) }
    Timer { running: Host.testHooks && Host.fakeTasks === ""; interval: 1200; onTriggered: Host.grabWhen(win, "ready") }
    // each cell: a whole-height hit area, a name for assistive technology, a click switches to that desktop
    Repeater {
        id: cellHits
        model: win.cellCount
        delegate: MouseArea {
            required property int index
            readonly property var c: win.lay.cells[index]
            readonly property int desk: win.cellFirst + index
            x: c[0] - win.fh(win.lay.cellGap); y: win.lay.pill[1]; width: c[2] + win.lay.cellGap; height: win.height - y
            Accessible.role: Accessible.Button
            Accessible.name: qsTr("Desktop %1").arg(desk + 1) + (desk === win.deskCurrent ? qsTr(", current") : "")
            Accessible.focusable: true
            Accessible.onPressAction: Host.switchDesktop(desk + 1)
            Keys.forwardTo: [kbd]
            onClicked: { Host.switchDesktop(desk + 1); Host.log("workspace", { "to": desk + 1 }); if (Host.testHooks) wsGrab.restart() }
        }
    }



    // ---- hiding: the dock hides when a window covers it (or always, with "Hide dock automatically") and comes back when the
    // pointer pushes against the bottom edge. It never repaints to move: the whole finished scene slides (a Standard spring),
    // or fades over 150 ms with reduced motion. The input mask is swapped once, when the move starts or ends.
    property bool pointerIn: false
    property bool covered: false
    readonly property bool wantHidden: (Host.autoHide || covered) && !pointerHeld
    // the pointer, a menu, the keyboard focus or a lifted icon keep the dock up
    readonly property bool pointerHeld: pointerIn && revealed || kf >= 0 || menuOpenNow || dragging
    property bool menuOpenNow: menuLoader.item ? menuLoader.item.visible : false
    property bool dragging: false
    property bool revealed: true               // false while hidden until the pointer has rested on the edge
    property bool hiddenState: false           // the settled state: true = hidden
    Spring {
        id: hideSpring
        target: win.hiddenState ? 1 : 0
        preset: Motion.STANDARD
        reduced: Host.reducedMotion
        eps: 0.002
    }
    readonly property real hideT: hideSpring.value
    // the scene moves as one: the window's content item is translated (or faded), nothing is repainted
    Binding { target: win.contentItem; property: "y"; value: Host.reducedMotion ? (win.hideT >= 0.999 ? win.height : 0) : Math.round(win.hideT * win.dockH * win.dpr) / win.dpr }
    Binding { target: win.contentItem; property: "x"; value: Math.round(win.recentreX * win.dpr) / win.dpr }
    Binding { target: win.contentItem; property: "opacity"; value: Host.reducedMotion ? 1 - win.hideT : 1 }
    Timer {   // hide 1 s after the pointer has gone
        id: hideDelay
        interval: 1000
        onTriggered: { if (win.wantHidden) { win.hiddenState = true; win.revealed = false; Host.setMaskStrip(win, "hidden"); Host.log("hide", {}); if (Host.testHooks) hideGrab.restart() } }
    }
    Timer {   // reveal after a short hold on the edge
        id: revealDelay
        interval: 150
        onTriggered: if (win.pointerIn) win.showNow()
    }
    Timer { id: hideGrab; interval: 900; onTriggered: Host.grabWhen(win, "hidden") }
    function showNow() {
        Host.log("show", {}); if (Host.testHooks) showGrab.restart()
        hiddenState = false; revealed = true
        publish()          // the outline is the input region again, from the first frame of the move
        hideCheck()
    }
    Timer { id: showGrab; interval: 700; onTriggered: Host.grabWhen(win, "shown") }
    function hideCheck() { if (wantHidden) hideDelay.restart(); else hideDelay.stop() }
    // nothing covers it any more (or the keyboard went to it): it comes back by itself
    onWantHiddenChanged: { if (!wantHidden && hiddenState) showNow(); else hideCheck() }
    // over a full-screen window the dock sits in the overlay layer, or the pointer could not reach it
    readonly property bool overlay: covered || hiddenState
    onOverlayChanged: Host.setOverlay(win, overlay)
    onPointerInChanged: {
        if (pointerIn && hiddenState) revealDelay.restart()
        else { revealDelay.stop(); hideCheck() }
    }
    onCoveredChanged: { Host.log("covered", { "covered": covered }); hideCheck() }

    // windows that cover the dock: a flat list of this screen's visible windows on this desktop
    Loader {   // only with real tasks: the fake task lists of the harness have no windows to cover the dock
        id: winLoader
        active: Host.fakeTasks === "" && !Host.noCover
        sourceComponent: TaskManager.TasksModel {
            groupMode: TaskManager.TasksModel.GroupDisabled
            filterByVirtualDesktop: true
            virtualDesktop: desktopInfo.currentDesktop
            filterByScreen: true
            screenGeometry: win.screen ? Qt.rect(win.screen.virtualX, win.screen.virtualY, win.screen.width, win.screen.height) : Qt.rect(0, 0, 0, 0)
            filterMinimized: true
            filterHidden: true
        }
    }
    readonly property var winModel: winLoader.item
    Timer { id: coverTimer; interval: 80; onTriggered: win.updateCovered() }
    Connections {
        target: win.winModel
        function onDataChanged() { coverTimer.restart() }
        function onRowsInserted() { coverTimer.restart() }
        function onRowsRemoved() { coverTimer.restart() }
        function onModelReset() { coverTimer.restart() }
    }
    function updateCovered() {
        if (!winModel) { covered = false; return }
        var top = screen.virtualY + screen.height - (dockH - lay.top)       // the dock's top edge, screen coordinates
        var b = lay.bounds, left = screen.virtualX + b[0], right = screen.virtualX + b[1]
        var hit = false
        for (var i = 0; i < winModel.count && !hit; ++i) {
            var ix = winModel.index(i, 0)
            if (winModel.data(ix, TaskManager.AbstractTasksModel.IsFullScreen)) { hit = true; break }
            var g = winModel.data(ix, TaskManager.AbstractTasksModel.Geometry)
            if (g && g.y + g.height > top && g.x < right && g.x + g.width > left) hit = true
        }
        covered = hit
    }
    onSlotCountChanged: coverTimer.restart()


    // ---- Trash: after the grid, behind a 1 px divider (the approved Trash end). Click opens it, right click has Open and Empty.
    readonly property real trashPlate: lay.trashPlate !== undefined ? lay.trashPlate : 0
    Loader {
        id: trashLoader
        active: win.trashOn
        z: 6
        sourceComponent: trashComp
    }
    readonly property var trashItem: trashLoader.item
    Component {
        id: trashComp
    Item {
        id: tItem
        z: 6
        readonly property real cxT: win.lay.trashCx !== undefined ? win.lay.trashCx : -1000
        x: cxT - win.fh(win.trashPlate); y: win.lay.cy - win.fh(win.trashPlate); width: win.trashPlate; height: width
        Spring { id: trashHover; target: trashArea.containsMouse && !win.dragging || win.menuSlot === -3 ? 1 : 0; preset: Motion.QUICK; reduced: Host.reducedMotion; eps: 0.01 }
        Rectangle {
            anchors.fill: parent
            radius: Math.round(12 * win.sizeFactor)
            color: win.pal.plate
            opacity: trashHover.value
            visible: opacity > 0.01
        }
        TaskIcon {
            id: trashIcon
            icon: win.trashFull ? "user-trash-full" : "user-trash"
            drawn: 42 * win.sizeFactor
            plate: win.trashPlate
            dpr: win.dpr
            width: box; height: box
            x: Math.floor((parent.width - box) * win.dpr / 2) / win.dpr
            y: Math.floor((parent.height - box) * win.dpr / 2) / win.dpr
        }
        // files dropped here go to the Trash; the outline is the one that marks a drop place in the strip
        DropArea {
            id: trashDrop
            anchors.fill: parent
            keys: ["text/uri-list"]
            // "copy": the app the files come from must not delete its own copy, the dock moves them itself
            onDropped: drop => {
                drop.accept(Qt.CopyAction)
                var left = Host.moveToTrash(drop.urls)
                win.trashNote = Ribbon.trashNote(left)
                if (left.length) { win.labelUsed = true; trashNoteT.restart() }
            }
        }
        Timer { id: trashNoteT; interval: 6000; onTriggered: win.trashNote = "" }
        Rectangle {
            visible: trashDrop.containsDrag
            anchors.fill: parent; radius: Math.round(12 * win.sizeFactor)
            color: "transparent"; border.color: win.pal.hover; border.width: 1
        }
        MouseArea {
            id: trashArea
            anchors.fill: parent
            hoverEnabled: true
            acceptedButtons: Qt.LeftButton | Qt.RightButton
            onClicked: mouse => { if (mouse.button === Qt.RightButton) win.openTrashMenu(); else { Host.log("trash", { "act": "open" }); Host.openTrash() } }
            onContainsMouseChanged: if (containsMouse) trashLabelT.restart(); else { trashLabelT.stop(); if (win.labelFor === -3) win.labelFor = -1 }
            Timer { id: trashLabelT; interval: Motion.LABEL_DELAY_MS; onTriggered: win.labelFor = -3 }
        }
        Accessible.role: Accessible.Button
        Accessible.name: win.trashFull ? qsTr("Trash, has items") : qsTr("Trash, empty")
        Accessible.description: win.trashNote
        Accessible.focusable: true
        Accessible.onPressAction: Host.openTrash()
        Keys.forwardTo: [kbd]
    }
    }
    function openTrashMenu() {
        menuUsed = true
        if (menuLoader.item) menuLoader.item.openForTrash()
        else menuLoader.loaded.connect(function () { menuLoader.item.openForTrash() })
    }

    // ---- keyboard: "Focus the dock" (Meta+Alt+D) puts a 2 px focus ring on the mark; Left and Right walk the mark, the apps,
    // the cells and the grid; Enter or Space acts as a click, the Menu key opens an app's menu, Esc gives the keyboard back.
    property int kf: -1
    readonly property int kfCount: 1 + slotCount + cellCount + 1 + (trashOn ? 1 : 0)
    function kfKind(i) { return i === 0 ? "mark" : i <= slotCount ? "app" : i <= slotCount + cellCount ? "cell" : i === slotCount + cellCount + 1 ? "grid" : "trash" }
    function kfRect(i) {   // x, y, w, h, radius of the ring's box
        var k = kfKind(i), l = lay
        if (k === "mark") return [markCx - fh(mpw), markCy - fh(mph), mpw, mph, Math.round(14 * sizeFactor)]
        if (k === "app") return [l.appCx[i - 1] - stripX - fh(l.plate), l.cy - fh(l.plate), l.plate, l.plate, l.plateRadius]
        if (k === "cell") { var c = l.cells[i - 1 - slotCount]; return [c[0], c[1], c[2], c[3], l.cellRadius] }
        if (k === "trash") return [l.trashCx - fh(l.trashPlate), l.cy - fh(l.trashPlate), l.trashPlate, l.trashPlate, Math.round(12 * sizeFactor)]
        return [l.gridCx - fh(l.gridPlate), l.cy - fh(l.gridPlate), l.gridPlate, l.gridPlate, l.plateRadius]
    }
    function focusDock() { kf = 0; Host.setKeyboard(win, true); kfFocus(); kfIdle.restart(); Host.log("focus", { "kf": kf }) }
    // The item under the ring holds the focus and hands its keys to kbd, so a screen reader says what the ring is on.
    function kfFocus() {
        var k = kfKind(kf), at = k === "mark" ? markArea : k === "app" ? taskView.itemAt(kf - 1) : k === "cell" ? cellHits.itemAt(kf - 1 - slotCount) : k === "trash" ? trashItem : gridArea
        at = at && at.hitArea || at || kbd
        at.forceActiveFocus()
    }
    function leaveFocus() { kf = -1; kfIdle.stop(); Host.setKeyboard(win, false); Host.log("focus", { "kf": -1 }) }
    function kfAct(i) {
        var k = kfKind(i)
        if (k === "mark") openLauncher(false)
        else if (k === "app") primary(i - 1)
        else if (k === "cell") Host.switchDesktop(cellFirst + (i - 1 - slotCount) + 1)
        else if (k === "trash") Host.openTrash()
        else openLauncher(true)
        Host.log("focusAct", { "kind": k, "i": i })
    }
    Item {
        id: kbd
        anchors.fill: parent
        focus: false
        Keys.onPressed: function (e) {
            if (win.kf < 0) return
            var n = win.kfCount
            if (e.key === Qt.Key_Right) win.kf = Math.min(n - 1, win.kf + 1)
            else if (e.key === Qt.Key_Left) win.kf = Math.max(0, win.kf - 1)
            else if (e.key === Qt.Key_Home) win.kf = Math.min(1, win.slotCount)          // the first app
            else if (e.key === Qt.Key_End) win.kf = win.slotCount > 0 ? win.slotCount : n - 1   // the last app
            else if (e.key === Qt.Key_Return || e.key === Qt.Key_Enter || e.key === Qt.Key_Space) { var i = win.kf; win.leaveFocus(); win.kfAct(i) }
            else if (e.key === Qt.Key_Menu && win.kfKind(win.kf) === "app") { var a = win.kf - 1; win.leaveFocus(); win.openMenu(a) }
            else if (e.key === Qt.Key_Menu && win.kfKind(win.kf) === "trash") { win.leaveFocus(); win.openTrashMenu() }
            else if (e.key === Qt.Key_Escape) win.leaveFocus()
            // Any other key means the user is typing somewhere else: give the keyboard back at once.
            else { win.leaveFocus(); return }
            kfIdle.restart()
            if (win.kfKind(win.kf) === "app") win.showApp(win.kf - 1)
            if (win.kf >= 0) win.kfFocus()
            e.accepted = true
            if (win.kf >= 0) { Host.log("focus", { "kf": win.kf, "kind": win.kfKind(win.kf) }); if (Host.testHooks) kfGrab.restart() }
        }
    }
    Timer { id: kfGrab; interval: 250; onTriggered: Host.grabWhen(win, "focus-" + win.kf) }
    // The dock holds the whole keyboard while its focus ring is on, so it lets go after 8 s without a key.
    Timer { id: kfIdle; interval: 8000; onTriggered: if (win.kf >= 0) win.leaveFocus() }
    Rectangle {   // the focus ring: 2 px, the accent green, on the device grid
        visible: win.kf >= 0
        readonly property var r: win.kf >= 0 ? win.kfRect(Math.min(win.kf, win.kfCount - 1)) : [0, 0, 0, 0, 0]
        x: r[0]; y: r[1]; width: r[2]; height: r[3]; radius: r[4]
        color: "transparent"; border.color: win.pal.focus; border.width: 2
        z: 20
    }

    // ---- the mark is the launcher button; the grid dots open the launcher's grid
    property bool launcherOpen: false      // a click toggles it; the launcher closing, or an app becoming active, clears it (Launcher.js)
    property var launcherIds: []           // the launchers that are open now, as they report it
    onLauncherIdsChanged: launcherOpen = Launcher.reported(launcherOpen, launcherIds)
    // Another launcher in the bar reports nothing, and one that failed to open can't: then the plate goes by itself.
    Timer { id: launcherUnheard; interval: 5000; onTriggered: win.launcherOpen = Launcher.reported(win.launcherOpen, win.launcherIds) }
    Connections {
        target: Host
        function onLauncherReported(id, shown) { win.launcherIds = Launcher.report(win.launcherIds, id, shown) }
        function onPlasmaGone() { win.launcherIds = [] }   // its launchers closed with it
    }
    property bool gridPressed: false
    readonly property real markCx: lay.markBox[0] + lay.markBox[2] / 2
    readonly property real markCy: lay.markBox[1] + lay.markBox[3] / 2
    readonly property real mpw: Math.round(64 * sizeFactor)
    readonly property real mph: Math.round(52 * sizeFactor)
    Spring { id: markHover; target: markArea.containsMouse && !win.dragging ? 1 : 0; preset: Motion.QUICK; reduced: Host.reducedMotion }
    Spring { id: gridHover; target: gridArea.containsMouse && !win.dragging ? 1 : 0; preset: Motion.QUICK; reduced: Host.reducedMotion }
    Rectangle {   // mark plate: in-use plate when open, an outlined ring on hover
        x: win.markCx - win.fh(win.mpw); y: win.markCy - win.fh(win.mph)
        width: win.mpw; height: win.mph; radius: Math.round(14 * win.sizeFactor)
        color: win.launcherOpen ? win.pal.plate : win.pal.lobe
        border.color: win.pal.hover; border.width: win.launcherOpen ? 0 : 1
        opacity: win.launcherOpen ? 1 : Math.max(0, Math.min(1, markHover.value))
        visible: opacity > 0
    }
    Rectangle {   // grid plate: a plate on hover, with the 1 px outline while pressed
        readonly property real ps: win.lay.gridPlate
        x: win.lay.gridCx - win.fh(ps); y: win.lay.cy - win.fh(ps)
        width: ps; height: ps; radius: win.lay.plateRadius
        color: win.pal.plate
        border.color: win.pal.hover; border.width: win.gridPressed ? 1 : 0
        opacity: win.gridPressed ? 1 : Math.max(0, Math.min(1, gridHover.value))
        visible: opacity > 0
    }
    onLauncherOpenChanged: collect()
    Timer { id: launcherGrab; interval: 250; onTriggered: Host.grabWhen(win, "launcher" + (launcherOpen ? "-open" : "-closed")) }

    // The Nizho mark in the hill, fitted into the layout's mark box and centred on the device grid.
    Image {
        readonly property bool light: Host.theme === "light"
        // The files are trimmed to the drawn part. Dark: nizho commit 02f1582, website/img/nizho-mark-on-dark.png
        // (the site now lives in nizho-os/nizhoweb). Light: assets/branding/nizho-mark.png.
        readonly property size full: light ? Qt.size(465, 411) : Qt.size(303, 268)
        readonly property var box: win.built.layout.markBox
        readonly property real fit: Math.min(box[2] / full.width, box[3] / full.height)
        readonly property real fw: Math.round(full.width * fit * win.dpr) / win.dpr
        readonly property real fh: Math.round(full.height * fit * win.dpr) / win.dpr
        x: box[0] + Math.floor((box[2] - fw) * win.dpr / 2) / win.dpr
        y: box[1] + Math.floor((box[3] - fh) * win.dpr / 2) / win.dpr
        width: fw
        height: fh
        source: "image://dock/" + (light ? "mark-light" : "mark-dark")
        sourceSize: Qt.size(Math.round(fw * win.dpr), Math.round(fh * win.dpr))
        smooth: true
        mipmap: true
        asynchronous: false
    }
    // whole-area hits: the mark and the grid take the full height of the dock below their top, as the cells will
    MouseArea {
        id: markArea
        x: win.markCx - win.fh(win.mpw); y: win.markCy - win.mph; width: win.mpw; height: win.height - y
        hoverEnabled: true; acceptedButtons: Qt.LeftButton
        Accessible.role: Accessible.Button
        Accessible.name: qsTr("Launcher")
        Accessible.focusable: true
        Accessible.onPressAction: win.openLauncher(false)
        Keys.forwardTo: [kbd]
        onClicked: win.openLauncher(false)
        onContainsMouseChanged: if (containsMouse) labelTimer0.restart(); else { labelTimer0.stop(); if (win.labelFor === -2) win.labelFor = -1 }
        Timer { id: labelTimer0; interval: Motion.LABEL_DELAY_MS; onTriggered: win.labelFor = -2 }
    }
    MouseArea {
        id: gridArea
        x: win.lay.gridCx - win.fh(win.lay.gridW); y: win.lay.pill[1]; width: win.lay.gridW; height: win.height - y
        hoverEnabled: true; acceptedButtons: Qt.LeftButton
        onPressed: win.gridPressed = true
        onReleased: win.gridPressed = false
        onCanceled: win.gridPressed = false
        Accessible.role: Accessible.Button
        Accessible.name: qsTr("All apps")
        Accessible.focusable: true
        Accessible.onPressAction: win.openLauncher(true)
        Keys.forwardTo: [kbd]
        onClicked: win.openLauncher(true)
    }
    // The launcher is the Plasma applet org.nizho.launcher; the same D-Bus call the top bar's brand button makes.
    function openLauncher(grid) {
        launcherOpen = Launcher.clicked(launcherOpen, launcherIds)
        Host.openLauncher(grid, launcherOpen)
        if (launcherOpen) launcherUnheard.restart()
        Host.log("launcher", { "grid": grid, "open": launcherOpen })
        if (Host.testHooks) launcherGrab.restart()
    }

    // ---- tasks: pinned and running apps from KDE's task manager (read-only here; pins are written in a later step)
    TaskManager.ActivityInfo { id: activityInfo }
    TaskManager.VirtualDesktopInfo { id: desktopInfo }
    TaskManager.TasksModel {
        id: tasksModel
        sortMode: TaskManager.TasksModel.SortManual
        groupMode: TaskManager.TasksModel.GroupApplications
        separateLaunchers: false
        launchInPlace: true
        hideActivatedLaunchers: true
        filterByVirtualDesktop: true
        virtualDesktop: desktopInfo.currentDesktop
        filterByActivity: activityInfo.currentActivity !== ""
        activity: activityInfo.currentActivity
        filterHidden: false   // minimised windows stay, with their dot
        launcherList: Host.pins
    }

    // Test hook: a fixed list with the same roles as the still's states 1 and 4.
    ListModel { id: fakeModel }
    function fillFake() {
        if (Host.fakeTasks === "") return
        var dir = Host.iconsDir
        var apps = [["org.kde.dolphin", "system-file-manager.svg"], ["org.kde.konsole", "utilities-terminal.svg"],
                    ["org.mozilla.firefox", "firefox.svg"], ["org.nizho.settings", "nizho-settings.svg"], ["org.kde.gwenview", "gwenview.svg"]]
        var run = [true, true, true, false, false]
        for (var i = 0; i < Host.fakeCount; ++i) {
            var k = i % apps.length
            fakeModel.append({ AppId: apps[k][0] + (i >= apps.length ? "." + i : ""), AppName: apps[k][0], IsLauncher: !run[k] || i >= apps.length, IsWindow: run[k] && i < apps.length, IsActive: i === 0,
                               IsDemandingAttention: Host.fakeTasks === "state4" && i === 1, IsStartup: false, IsMinimized: false,
                               decoration: dir + "/" + apps[k][1] })
        }
    }

    Item {   // the strip between the caret ends; it clips only while it slides, at rest every app in it is whole
        id: stripClip
        readonly property real x0: win.scrolling ? Math.max(win.lay.pill[0], win.view.left) : 0
        x: x0; width: (win.scrolling ? Math.min(win.lay.pill[2], win.view.right) : win.width) - x0; height: win.height
        clip: win.scrolling && win.slideX !== win.view.off
    Item {
        x: -stripClip.x; width: win.width; height: win.height
    Repeater {
        id: taskView
        model: Host.fakeTasks !== "" ? fakeModel : tasksModel
        delegate: Item {
            id: slot
            required property int index
            required property var model
            readonly property string appId: model.AppId || ""
            readonly property bool running: model.IsWindow === true
            readonly property bool active: model.IsActive === true && model.IsWindow === true
            readonly property bool attention: model.IsDemandingAttention === true
            readonly property bool starting: model.IsStartup === true
            readonly property bool minimized: model.IsMinimized === true
            readonly property real cx: win.lay.appCx[index] !== undefined ? win.lay.appCx[index] - win.stripX : -1000
            readonly property bool shown: win.whole(index)               // at rest; an app is shown whole or not at all
            readonly property bool passing: win.scrolling && win.slideX !== win.view.off   // the strip is sliding: apps come and go at the edges
            enabled: shown
            visible: shown || passing
            readonly property Item hitArea: hit
            readonly property var marks: Ribbon.indicators(win.built.c, cx)

            function report(why) {
                Host.log("task", { "i": index, "why": why, "AppId": appId, "AppName": model.AppName || "", "IsLauncher": model.IsLauncher === true,
                                   "IsWindow": running, "IsActive": active, "IsMinimized": minimized, "IsStartup": starting,
                                   "IsDemandingAttention": attention, "iconBox": icon.box })
            }
            Component.onCompleted: { report("added"); win.collect() }
            Component.onDestruction: { Host.log("task", { "i": index, "why": "removed", "AppId": appId }); win.collect() }
            onRunningChanged: report("IsWindow")
            onActiveChanged: { report("IsActive"); if (active) win.launcherOpen = false }
            onAttentionChanged: { report("IsDemandingAttention"); if (attention) Host.grabWhen(win, "attention") }
            onStartingChanged: { report("IsStartup"); if (starting) Host.grabWhen(win, "startup") }
            onMinimizedChanged: report("IsMinimized")

            // hover: a solid plate behind the icon (no zoom); a Quick spring follows the pointer, or a 150 ms cross-fade with reduced motion
            Spring { id: hoverSpring; target: hit.containsMouse || win.menuSlot === slot.index ? 1 : 0; preset: Motion.QUICK; reduced: Host.reducedMotion }
            readonly property real hoverT: hoverSpring.value
            Rectangle {
                readonly property real ps: win.lay.plate
                x: slot.cx - win.fh(ps)
                y: win.lay.cy - win.fh(ps)
                width: ps; height: ps
                radius: win.lay.plateRadius
                color: win.pal.plate
                opacity: Math.max(0, Math.min(1, slot.hoverT))
                visible: opacity > 0
            }

            TaskIcon {
                id: icon
                icon: slot.model.decoration
                drawn: win.lay.drawn
                plate: win.lay.plate
                dpr: win.dpr
                width: box
                height: box
                x: slot.cx + slot.dragDx - Math.floor(box * win.dpr / 2) / win.dpr
                y: win.lay.cy - Math.floor(box * win.dpr / 2) / win.dpr
                opacity: slot.starting ? 0.5 : 1
                z: slot.lifted ? 2 : 0
            }
            // drag to reorder: the icon follows the pointer, an outline marks where it will land
            property bool lifted: false
            z: lifted ? 10 : 0
            property real dragDx: 0
            readonly property int dropIndex: {
                if (!lifted) return index
                var best = index, bd = 1e9
                for (var k = 0; k < win.slotCount; ++k) {
                    if (!win.whole(k)) continue
                    var d = Math.abs(cx + dragDx - (win.lay.appCx[k] - win.stripX))
                    if (d < bd) { bd = d; best = k }
                }
                return best
            }
            Rectangle {
                visible: slot.lifted
                readonly property real ps: win.lay.plate
                x: win.lay.appCx[slot.dropIndex] - win.stripX - win.fh(ps); y: win.lay.cy - win.fh(ps)
                width: ps; height: ps; radius: win.lay.plateRadius
                color: "transparent"; border.color: win.pal.hover; border.width: 1
            }
            // what the app is doing: a dot (open or starting), a bar (in use), a dot and a corner badge (needs you)
            readonly property var markRows: {
                var m = marks, rows = []
                if (lifted) return rows   // its marks hide while it is lifted
                if (attention) {
                    rows.push(m.dot.concat([win.pal.attn]))
                    rows.push(m.ring.concat([win.pal.pill]))
                    rows.push(m.badge.concat([win.pal.attn]))
                } else if (active) {
                    rows.push(m.bar.concat([win.pal.focus]))
                } else if (running || starting) {
                    rows.push(m.dot.concat([win.pal.run]))
                }
                return rows
            }
            onMarkRowsChanged: win.collect()

            // The whole slot is the hit area: one pitch wide, the pill's full height
            MouseArea {
                id: hit
                Accessible.role: Accessible.Button
                // the state is a dot, a bar or a badge on screen, so it is said in words here
                Accessible.name: (slot.model.AppName || slot.model.display || slot.appId)
                    + (slot.attention ? qsTr(", needs attention") : slot.active ? qsTr(", in use") : slot.starting ? qsTr(", starting") : slot.running ? qsTr(", open") : "")
                Accessible.focusable: true
                Accessible.onPressAction: win.primary(slot.index)
                Keys.forwardTo: [kbd]
                x: slot.cx - win.fh(win.lay.slotW); y: win.lay.pill[1]
                width: win.lay.slotW; height: win.lay.pill[3] - win.lay.pill[1]
                hoverEnabled: true
                acceptedButtons: Qt.LeftButton | Qt.MiddleButton | Qt.RightButton
                property real pressX: 0
                property bool wasDrag: false
                onPressed: mouse => { pressX = mouse.x; wasDrag = false }
                onPositionChanged: mouse => {
                    if (!pressed || !(pressedButtons & Qt.LeftButton)) return
                    var dx = mouse.x - pressX
                    if (!slot.lifted && Math.abs(dx) > 6 * win.sizeFactor) { slot.lifted = true; win.dragging = true; labelTimer.stop(); win.labelFor = -1; Host.log("drag", { "i": slot.index, "state": "lift" }); lifeGrab.restart() }
                    if (slot.lifted) slot.dragDx = dx
                }
                onReleased: mouse => {
                    if (!slot.lifted) return
                    wasDrag = true
                    var to = slot.dropIndex, from = slot.index
                    slot.lifted = false; slot.dragDx = 0; win.dragging = false
                    Host.log("drag", { "i": from, "state": "drop", "to": to })
                    if (to !== from && Host.fakeTasks === "") { tasksModel.move(from, to); pinSave.restart() }
                }
                onClicked: mouse => {
                    if (wasDrag) return
                    if (mouse.button === Qt.RightButton) win.openMenu(slot.index)
                    else if (mouse.button === Qt.MiddleButton) win.newWindow(slot.index)
                    else win.primary(slot.index)
                }
                onWheel: wheel => {
                    // over an app the wheel goes through its windows; Shift or a sideways swipe moves the strip
                    var side = wheel.angleDelta.x !== 0 ? wheel.angleDelta.x : (wheel.modifiers & Qt.ShiftModifier) ? wheel.angleDelta.y : 0
                    if (side !== 0) { var s = win.wheelStep(side); if (win.scrolling && s !== 0) win.scrollBy(s) }
                    else { var c = win.wheelStep(wheel.angleDelta.y); if (c !== 0) win.cycle(slot.index, c > 0 ? 1 : -1) }
                    wheel.accepted = true
                }
                onContainsMouseChanged: {
                    if (containsMouse) { win.publishGeometry(slot.index, hit); labelTimer.restart() }
                    else { labelTimer.stop(); if (win.labelFor === slot.index) win.labelFor = -1 }
                }
                Timer {
                    id: labelTimer
                    interval: Motion.LABEL_DELAY_MS
                    onTriggered: { win.labelFor = slot.index; Host.log("label", { "i": slot.index, "text": slot.model.AppName || "" }); Host.grabWhen(win, "hover") }
                }
            }
        }
    }
    }
    }

    property bool menuUsed: false
    // the plate stays behind the item whose menu is open (-3: the Trash; -1: none)
    readonly property int menuSlot: !menuOpenNow ? -1 : menuLoader.item.trashMode ? -3 : menuLoader.item.slot
    Loader { id: menuLoader; active: win.menuUsed; sourceComponent: DockMenu { dock: win } }
    function taskAt(i) { return taskView.itemAt(i) }
    function isPinned(i) {
        var it = taskView.itemAt(i)
        return !!it && Host.fakeTasks === "" && tasksModel.launcherPosition(it.model.LauncherUrlWithoutIcon) !== -1
    }
    function togglePin(i) {
        var it = taskView.itemAt(i)
        if (!it || Host.fakeTasks !== "") return
        var url = it.model.LauncherUrlWithoutIcon
        var was = tasksModel.launcherPosition(url) !== -1
        pinsByUser = true
        if (was) tasksModel.requestRemoveLauncher(url)
        else tasksModel.requestAddLauncher(url)
        Host.log("pin", { "url": url.toString(), "was": was, "now": tasksModel.launcherPosition(url), "list": tasksModel.launcherList.join(" ") })
    }
    // the pinned apps in the order the dock shows them (the model's own list keeps the old order after a move)
    function pinnedInOrder() {
        var out = []
        for (var i = 0; i < taskView.count; ++i) {
            var it = taskView.itemAt(i)
            if (!it) continue
            var url = it.model.LauncherUrlWithoutIcon
            if (url && tasksModel.launcherPosition(url) !== -1) out.push(url.toString())
        }
        return out
    }
    function closeApp(i) { if (Host.fakeTasks === "") tasksModel.requestClose(modelIndex(i)) }
    function openMenu(i) {
        menuUsed = true
        if (menuLoader.item) menuLoader.item.openFor(i)
        else menuLoader.loaded.connect(function () { menuLoader.item.openFor(i) })
    }
    // set by the user's own pin, unpin or reorder, so loading the list at start-up is never written back
    property bool pinsByUser: false
    // the model applies a move a moment later, so the order is read back after a short wait
    Timer { id: pinSave; interval: 150; onTriggered: { var l = win.pinnedInOrder(); Host.savePins(l); Host.log("pinsSaved", { "list": l.join(" ") }) } }
    Timer { id: lifeGrab; interval: 450; onTriggered: if (Host.testHooks) Host.grabWhen(win, "lift") }
    // pins survive a restart: every change of the launcher list is written to the dock's own config
    Connections { target: tasksModel; function onLauncherListChanged() { if (win.pinsByUser && Host.fakeTasks === "") { Host.savePins(tasksModel.launcherList); win.pinsByUser = false } } }

    // the .desktop file of an installed app, dropped on the dock, is pinned
    DropArea {
        anchors.fill: parent
        keys: ["text/uri-list"]
        onDropped: drop => {
            if (Host.fakeTasks !== "") return
            for (var i = 0; i < drop.urls.length; ++i) {
                var u = Host.installedApp(drop.urls[i])
                if (!u) continue
                pinsByUser = true
                tasksModel.requestAddLauncher(u)
                Host.log("dropPin", { "url": u })
            }
        }
    }
    // ---- what a click does (real tasks only; the fake model has no actions)
    property int labelFor: -1
    property string trashNote: ""   // files that could not go to the Trash: shown over it for a few seconds
    function fh(v) { return Math.floor(v * dpr / 2) / dpr }   // v // 2 on the device grid
    function modelIndex(i) { return tasksModel.makeModelIndex(i) }
    function publishGeometry(i, item) {
        if (Host.fakeTasks !== "") return
        var p = item.mapToItem(null, 0, 0)
        // global position of a bottom-anchored layer window: the screen's own origin plus its bottom edge
        tasksModel.requestPublishDelegateGeometry(modelIndex(i), Qt.rect(screen.virtualX + p.x, screen.virtualY + screen.height - height + p.y, item.width, item.height), item)
    }
    // click: start a pinned app; several windows: spread them with KWin's window view; one window: minimise if it is the
    // active one, else bring it forward
    function primary(i) {
        var it = taskView.itemAt(i)
        if (!it) return
        var what
        if (Host.fakeTasks !== "") what = "fake"
        else if (!it.running && !it.starting) { tasksModel.requestNewInstance(modelIndex(i)); what = "launch" }
        else if ((it.model.ChildCount || 0) >= 2) { what = Host.windowView(it.model.WinIdList) ? "windowView" : "activate-first"; if (what !== "windowView") tasksModel.requestActivate(modelIndex(i)) }
        else if (it.active) { tasksModel.requestToggleMinimized(modelIndex(i)); what = "minimise" }
        else { tasksModel.requestActivate(modelIndex(i)); what = it.minimized ? "restore" : "activate" }
        Host.log("action", { "i": i, "AppId": it.appId, "button": "left", "did": what })
    }
    function newWindow(i) {
        var it = taskView.itemAt(i)
        if (!it) return
        if (Host.fakeTasks === "") tasksModel.requestNewInstance(modelIndex(i))
        Host.log("action", { "i": i, "AppId": it.appId, "button": "middle", "did": "newWindow" })
    }
    // wheel: go through the app's windows, in the model's order
    function cycle(i, dir) {
        var it = taskView.itemAt(i)
        if (!it || Host.fakeTasks !== "") return
        var n = it.model.ChildCount || 0
        if (n < 2) { Host.log("action", { "i": i, "button": "wheel", "did": "none (fewer than two windows)" }); return }
        var cur = -1
        for (var c = 0; c < n; ++c)
            if (tasksModel.data(tasksModel.makeModelIndex(i, c), TaskManager.AbstractTasksModel.IsActive)) cur = c
        var next = (cur + dir + n) % n
        tasksModel.requestActivate(tasksModel.makeModelIndex(i, next))
        Host.log("action", { "i": i, "button": "wheel", "did": "cycle", "from": cur, "to": next })
    }

    // The name label is its own small layer window (see Label.qml): an xdg popup cannot hang off a layer surface.
    // made on the first hover, not at start-up: until then the dock has one window less
    property bool labelUsed: false
    onLabelForChanged: if (labelFor !== -1) labelUsed = true
    Loader { active: win.labelUsed; sourceComponent: Label { dock: win } }
    readonly property var labelItem: labelFor >= 0 && labelFor < taskView.count ? taskView.itemAt(labelFor) : null
    readonly property int capCount: labelFor === -5 ? hiddenRight : hiddenLeft
    readonly property string labelText: dragging ? "" : trashNote !== "" ? trashNote : labelFor <= -4 ? (capCount === 1 ? qsTr("1 more app") : qsTr("%1 more apps").arg(capCount)) : labelFor === -3 ? qsTr("Trash") : labelFor === -2 ? qsTr("Launcher") : (labelItem ? (labelItem.model.AppName || labelItem.model.display || "") : "")
    readonly property real labelCx: trashNote !== "" && trashItem ? trashItem.cxT : labelFor === -5 ? view.right + capW / 2 : labelFor === -4 ? view.left - capW / 2 : labelFor === -3 ? (trashItem ? trashItem.cxT : 0) : labelFor === -2 ? markCx : (labelItem ? labelItem.cx : 0)
    readonly property real labelTop: labelFor === -2 && trashNote === "" ? lay.crown : lay.top

    // Indicators and the launcher grid are painted by one marks-only surface above the icons, so every edge sits on the device grid.
    property var allMarks: []

    // ---- overflow: a 24 px end on the side where apps are hidden, with a bold caret (14 px) and a 1 px divider.
    // Click: a page along; the wheel: one app. After 300 ms its label says how many apps are behind it.
    readonly property int capW: 24
    property int capHover: -1               // 0 left, 1 right
    readonly property var capPlates: {      // painted by the surface, kept inside the pill's shape
        var o = [], f = function (s) { return String(s === capHover ? pal.plate : pal.pill) }
        if (view.moreLeft) o.push([view.left - capW, capW, f(0)])
        if (view.moreRight) o.push([view.right, capW, f(1)])
        return o
    }
    function capRows() {
        var p = lay.pill, e = Ribbon.edgeOf(dpr), y0 = p[1] + Math.round(8 * sizeFactor), h = p[3] - p[1] - 2 * Math.round(8 * sizeFactor), o = []
        if (view.moreLeft) o.push([view.left - e, y0, e, h, 0, pal.pilledge])
        if (view.moreRight) o.push([view.right, y0, e, h, 0, pal.pilledge])
        return o
    }
    Repeater {
        model: win.scrolling ? 2 : 0
        delegate: Item {
            id: cap
            required property int index
            readonly property bool isRight: index === 1
            readonly property bool more: isRight ? win.view.moreRight : win.view.moreLeft
            readonly property int count: isRight ? win.hiddenRight : win.hiddenLeft
            visible: more
            x: isRight ? win.view.right : win.view.left - win.capW; y: win.lay.pill[1]; width: win.capW; height: win.lay.pill[3] - win.lay.pill[1]
            z: 6
            Image {
                readonly property int px: 14
                x: Math.floor((cap.width - px) * win.dpr / 2) / win.dpr; y: win.lay.cy - cap.y - win.fh(px)
                width: px; height: px; sourceSize: Qt.size(px * win.dpr, px * win.dpr); smooth: false
                source: "image://dock/" + (cap.isRight ? "caret-right" : "caret-left") + "/" + String(win.capHover === cap.index ? win.pal.ink : win.pal.ink2).slice(1)
            }
            MouseArea {
                anchors.fill: parent
                hoverEnabled: true
                onClicked: win.scrollPage(cap.isRight ? 1 : -1)
                onWheel: wheel => { var s = win.wheelStep(wheel.angleDelta.y !== 0 ? wheel.angleDelta.y : wheel.angleDelta.x); if (s !== 0) win.scrollBy(s); wheel.accepted = true }
                readonly property bool over: containsMouse && cap.more
                onOverChanged: {
                    if (over) { win.capHover = cap.index; capLabelT.restart() }
                    else { capLabelT.stop(); if (win.capHover === cap.index) win.capHover = -1; if (win.labelFor === -4 - cap.index) win.labelFor = -1 }
                }
                Timer { id: capLabelT; interval: Motion.LABEL_DELAY_MS; onTriggered: win.labelFor = -4 - cap.index }
            }
            Accessible.role: Accessible.Button
            Accessible.name: cap.isRight ? qsTr("Show more apps, %1 more").arg(cap.count) : qsTr("Show earlier apps, %1 earlier").arg(cap.count)
            Accessible.onPressAction: win.scrollPage(cap.isRight ? 1 : -1)
        }
    }

    function collect() { Qt.callLater(doCollect) }
    function doCollect() {
        var rows = []
        for (var i = 0; i < taskView.count; ++i) {
            var it = taskView.itemAt(i)
            if (it && (it.shown && !it.passing || it.passing && it.cx - fh(lay.plate) >= view.left && it.cx + fh(lay.plate) <= view.right)) rows = rows.concat(it.markRows)
        }
        if (launcherOpen) rows.push(Ribbon.indicators(built.c, markCx).bar.concat([pal.focus]))
        rows = rows.concat(cellRows(), capRows())
        if (trashOn && lay.trashDiv !== undefined) rows.push([lay.trashDiv, lay.cy - fh(lay.trashDivH), Ribbon.edgeOf(dpr), lay.trashDivH, 0, pal.pilledge])
        // the launcher grid
        for (var g = 0; g < lay.gridDots.length; ++g) rows.push(lay.gridDots[g].slice(0, 4).concat([lay.gridDots[g][2] / 2, pal.ink]))
        allMarks = rows
    }
    // the marks are painted from a list of rows that holds their colours: a new palette needs a new list
    onPalChanged: collect()
    onLayChanged: collect()
    onViewChanged: collect()
    onStripXChanged: collect()
    onCellCountChanged: collect()
    onDeskCurrentChanged: collect()
    RibbonSurface {
        anchors.fill: parent
        dpr: win.dpr
        marks: win.allMarks
    }
}
