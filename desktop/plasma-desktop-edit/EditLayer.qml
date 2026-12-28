// The desktop while its widgets are being edited: the snap grid, a frame over every widget, the "Add widgets"
// panel and a line with the keys. It only draws and decides; `desk` (EditWidgets.qml) changes the desktop.
import QtQuick
import org.nizho.motion as Motion
import org.nizho.ribbon
import "EditGrid.js" as Grid

FocusScope {
    id: sheet

    // entries [{ id, item, plugin, name, sizes, size }], lift(item), move(item, x, y),
    // place(item, rect), resize(entry, size, rect), remove(item), add(plugin, size, rect), files(): the rectangles of the
    // files on the desktop, waiting: how many widgets have no room on this screen
    required property var desk
    property bool dark: false
    // The item the grid is drawn on, under the widgets.
    property Item floor: sheet
    // Room the panel and the line with the keys leave for the dock at the bottom of the screen.
    property int dockRoom: 0
    // How far the dock reaches up. The cards end above it.
    property int dockTop: 0
    property var tr: function (s, a, b) { return String(s).replace("%1", a).replace("%2", b) }
    signal finished()

    readonly property var look: measures
    QtObject {
        id: measures
        readonly property var t: Ribbon.tokens(sheet.dark, false)
        readonly property real dpr: sheet.Window.window ? sheet.Window.window.devicePixelRatio : 1   // not the screen's, a whole number on Wayland
        readonly property int s: 1
        function px(v) { return Math.round(v * dpr) / dpr }
    }
    // The crosses and the outline stand on the wallpaper, not on a card.
    readonly property color ink: dark ? "#F1F1F1" : "#1A211E"
    // Where cards can stand: not where the dock is.
    readonly property var area: ({ width: width, height: height - dockTop })

    property var moving: null      // the frame being dragged
    property var adding: null      // { entry, size } dragged out of the panel
    property var target: null      // where it would land
    property var stretched: null   // { frame, size, rect } while a corner is dragged
    property string notice: ""
    readonly property string full: tr("No free place for this size. Make room on the desktop first.")
    property var before
    property bool panelLeft: false
    // While a widget is dragged the panel is off the screen, so the cells behind it can be seen and reached. One that is
    // dragged out of the panel has to leave it first: let go over the panel, nothing is added.
    property bool outside: false
    readonly property bool away: moving !== null || (adding !== null && outside)
    onAwayChanged: slide.go(away ? 1 : 0)
    // Less motion was asked for: the panel goes and comes without moving.
    property bool still: false
    Motion.Spring { id: slide; epsilon: 0.001; reduced: sheet.still }
    // Esc ended a drag while the button is still down: ignore the rest of it.
    property bool halted: false
    // The selected widget on the desktop. The frames are made anew when the list changes; the new one takes the focus.
    property Item chosen: null
    readonly property rect panelBox: Qt.rect(panel.place, panel.y, panel.width, panel.height)

    // A card is one drawing in every language; so is this layer over the cards.
    LayoutMirroring.enabled: false
    LayoutMirroring.childrenInherit: true

    function finish() { putBack(); finished() }
    function frames() {
        var out = []
        for (var i = 0; i < marks.count; i++)
            if (marks.itemAt(i))
                out.push(marks.itemAt(i))
        return out
    }
    function others(frame) {
        return frames().filter(function (f) { return f !== frame })
            .map(function (f) { return { x: f.entry.item.x, y: f.entry.item.y, width: f.entry.item.width, height: f.entry.item.height } })
    }
    function plain(r) { return { x: r.x, y: r.y, width: r.width, height: r.height } }

    // ---- moving with the pointer ----
    function lift(frame) {
        before = plain(frame.box)
        moving = frame
        notice = ""
        desk.lift(frame.entry.item)
    }
    function startAdding(entry, size) {
        var d = Grid.dims(size)
        outside = false
        adding = { entry: entry, size: size }
        notice = ""
        ghost.width = d.width; ghost.height = d.height
    }
    function carry(x, y, px, py) {
        var thing = moving ? moving.entry.item : ghost
        if (moving)
            desk.move(moving.entry.item, look.px(x), look.px(y))
        else {
            ghost.x = look.px(x); ghost.y = look.px(y)
        }
        if (!Grid.overlaps({ x: px, y: py, width: 1, height: 1 }, plain(panelBox)))
            outside = true
        var r = { x: x, y: y, width: thing.width, height: thing.height }
        target = adding && !outside ? null : Grid.nearest(r, area, others(moving), desk.files())
    }
    function drop() {
        if (moving) {
            desk.place(moving.entry.item, target || before)
        } else if (adding && target) {
            desk.add(adding.entry.plugin, adding.size, target)
        }
        // The panel comes back where it does not cover the widget.
        if (target)
            clearOf(target)
        else if (moving)
            notice = full
        moving = null; adding = null; target = null
    }
    function putBack() {
        if (moving)
            desk.place(moving.entry.item, before)
        moving = null; adding = null; target = null; stretched = null
    }

    // ---- sizes ----
    function sized(frame, size) {
        return Grid.sized(plain(frame.box), Grid.dims(size), area, others(frame), desk.files())
    }
    function stretch(frame, w, h) {
        var size = Grid.sizeFor(frame.entry.sizes, w, h)
        stretched = { frame: frame, size: size, rect: sized(frame, size) }
        target = stretched.rect
    }
    function endStretch(keep) {
        var s = stretched
        stretched = null; target = null
        if (keep && s && s.rect && s.size !== s.frame.entry.size)
            desk.resize(s.frame.entry, s.size, s.rect)
    }

    // ---- one widget, from the keyboard or its button ----
    function moveBy(frame, dx, dy) {
        var r = Grid.step(plain(frame.box), dx, dy, area, others(frame), desk.files())
        if (!r)
            return
        desk.lift(frame.entry.item)
        desk.place(frame.entry.item, r)
        clearOf(r)
    }
    function resizeBy(frame, dx, dy) {
        var size = Grid.sizeStep(frame.entry.sizes, frame.entry.size, dx, dy)
        var r = size !== "" ? sized(frame, size) : null
        if (!r)
            return
        desk.resize(frame.entry, size, r)
        clearOf(r)
    }
    function removeWidget(frame) {
        var all = frames(), at = all.indexOf(frame)
        var next = all[at + 1] || all[at - 1]
        chosen = next ? next.entry.item : null
        if (!next) panel.stops[1].forceActiveFocus()
        desk.remove(frame.entry.item)
    }
    // Widgets on their way: Plasma needs a moment to make one, and the next must not go to the same place.
    property var coming: []
    Connections {
        target: sheet.desk
        function onEntriesChanged() {
            var there = sheet.desk.entries.map(function (e) { return { x: e.item.x, y: e.item.y, width: e.item.width, height: e.item.height } })
            sheet.coming = sheet.coming.filter(function (r) { return !there.some(function (t) { return Grid.overlaps(t, r) }) })
        }
    }
    Timer { id: late; interval: 2000; onTriggered: sheet.coming = [] }
    function addWidget(plugin, size) {
        var taken = others(null).concat(coming), files = desk.files()
        // The one that was added last has the highest number.
        var last = coming.length > 0 ? coming[coming.length - 1] : null
        if (!last && desk.entries.length > 0) {
            var newest = desk.entries.reduce(function (a, b) { return b.id > a.id ? b : a })
            last = taken[desk.entries.indexOf(newest)]
        }
        var r = Grid.next(Grid.dims(size), area, taken, last, files.concat([plain(panelBox)]))
        if (!r) {
            // Only behind the panel: it goes to the other side.
            r = Grid.next(Grid.dims(size), area, taken, last, files)
            if (r)
                clearOf(r)
        }
        notice = r ? "" : full
        if (!r)
            return
        coming = coming.concat([r])
        late.restart()
        desk.add(plugin, size, r)
    }
    // The selected widget must be in view: the panel gives way.
    function clearOf(r) { if (Grid.overlaps(plain(r), plain(panelBox))) panelLeft = !panelLeft }

    // ---- focus ----
    function start() {
        if (desk.waiting > 0)
            notice = tr("Widgets without room on this screen: %1. They come back on a larger one.", desk.waiting)
        panel.stops[0].forceActiveFocus()
    }
    function selected() { return frames().filter(function (f) { return f.activeFocus })[0] || null }
    function tab(by) {
        var stops = frames().concat(panel.stops)
        var at = stops.findIndex(function (s) { return s.activeFocus })
        var next = stops[(at + by + stops.length) % stops.length]
        next.forceActiveFocus()
        if (next.entry && next.box)
            clearOf(next.box)
    }
    Keys.priority: Keys.BeforeItem
    Keys.onPressed: (e) => {
        var arrows = {}
        arrows[Qt.Key_Left] = [-1, 0]; arrows[Qt.Key_Right] = [1, 0]; arrows[Qt.Key_Up] = [0, -1]; arrows[Qt.Key_Down] = [0, 1]
        var frame = selected()
        if (e.key === Qt.Key_Escape) {
            if (moving || adding || stretched) { putBack(); halted = true }
            else finish()
        } else if (e.key === Qt.Key_Tab || e.key === Qt.Key_Backtab) {
            tab(e.key === Qt.Key_Tab ? 1 : -1)
        } else if (frame && arrows[e.key]) {
            var a = arrows[e.key]
            if (e.modifiers & Qt.ShiftModifier) resizeBy(frame, a[0], a[1])
            else moveBy(frame, a[0], a[1])
        } else if (frame && e.key === Qt.Key_Delete) {
            removeWidget(frame)
        } else if (e.text.trim() !== "" && e.text >= " " && e.text !== "\x7f" && !(e.modifiers & (Qt.ControlModifier | Qt.AltModifier | Qt.MetaModifier))) {
            // Typing searches, whatever is selected.
            panel.type(e.text)
        }
        // The rest stops here. On the desktop behind, a letter opens Plasma's own search, which ends the editing, and
        // Delete is about the files.
        e.accepted = true
    }

    // The desktop behind takes no clicks while its widgets are edited.
    MouseArea { anchors.fill: parent; acceptedButtons: Qt.AllButtons; onWheel: (w) => { w.accepted = true } }

    // The widgets as rectangles. In the lower rows the cells from the top and from the dock can lie across each other: a
    // cross that would touch a widget is left out.
    readonly property var cardBoxes: {
        var out = []
        for (var i = 0; i < marks.count; i++)
            if (marks.itemAt(i))
                out.push(plain(marks.itemAt(i)))
        return out
    }
    // Where the buttons of the widgets stand: a cross there would touch them.
    readonly property var buttonPoints: {
        var out = []
        for (var i = 0; i < marks.count; i++) {
            var f = marks.itemAt(i)
            if (f)
                out.push({ x: f.x + 4, y: f.y + 4 }, { x: f.x + f.width - 2, y: f.y + f.height - 2 })
        }
        return out
    }
    // The grid lies under the widgets.
    Item {
        objectName: "ground"
        parent: sheet.floor
        anchors.fill: parent
        Repeater {
            model: Grid.crosses(sheet.area)
            Item {
                id: cross
                required property var modelData
                readonly property var room: ({ x: x - 8, y: y - 8, width: 16, height: 16 })
                objectName: "cross"
                visible: !(!sheet.away && Grid.overlaps(room, sheet.plain(sheet.panelBox))) && !(keys.visible && Grid.overlaps(room, sheet.plain(keys)))
                         && !sheet.buttonPoints.some(function (p) { return Math.abs(p.x - cross.x) < 20 && Math.abs(p.y - cross.y) < 20 })
                         && !sheet.cardBoxes.some(function (b) { return Grid.overlaps({ x: cross.x - 6, y: cross.y - 6, width: 12, height: 12 }, b) })
                x: sheet.look.px(modelData.x); y: sheet.look.px(modelData.y)
                Rectangle { x: -sheet.look.px(4); width: sheet.look.px(4) * 2 + height; height: sheet.look.px(1); color: sheet.ink }
                Rectangle { y: -sheet.look.px(4); height: sheet.look.px(4) * 2 + width; width: sheet.look.px(1); color: sheet.ink }
            }
        }
        Rectangle {
            objectName: "target"
            visible: sheet.target !== null
            x: sheet.target ? sheet.look.px(sheet.target.x) : 0; y: sheet.target ? sheet.look.px(sheet.target.y) : 0
            width: sheet.target ? sheet.target.width : 0; height: sheet.target ? sheet.target.height : 0
            radius: 20
            color: "transparent"
            border.width: sheet.look.px(1)
            border.color: sheet.ink
        }
    }
    Repeater {
        id: marks
        model: sheet.desk.entries
        WidgetFrame {
            required property var modelData
            objectName: "frame"
            editor: sheet
            entry: modelData
        }
    }

    // The keys, on one line, above the dock. Only as wide as its words. Away while a widget stands there
    // or is dragged.
    Rectangle {
        id: keys
        objectName: "keys"
        readonly property real most: sheet.width - 48 - panel.width - 16
        x: sheet.look.px(sheet.panelLeft ? sheet.width - Grid.edge - width : Grid.edge)
        y: sheet.look.px(sheet.height - sheet.dockRoom - 12 - height)
        width: Math.min(most, words.widest + 32); height: words.height + 20
        visible: {
            if (sheet.away)
                return false
            for (var i = 0; i < marks.count; i++) {
                var f = marks.itemAt(i)
                if (f && Grid.overlaps(sheet.plain(f), sheet.plain(keys)))
                    return false
            }
            return true
        }
        radius: 18
        color: sheet.look.t.sf
        border.width: sheet.look.px(1)
        border.color: sheet.look.t.edge
        // Breaks only between two of them, and a line never ends with a dot.
        Flow {
            id: words
            property int made: 0   // the words that are there: itemAt() alone does not tell when one comes
            readonly property real widest: {
                var w = made * 0
                for (var i = 0; i < keyWords.count; i++) {
                    var k = keyWords.itemAt(i)
                    if (k)
                        w = Math.max(w, k.x + k.wide)
                }
                return Math.ceil(w)
            }
            x: sheet.look.px(16); y: sheet.look.px(10)
            width: parent.most - 32
            Repeater {
                id: keyWords
                onItemAdded: words.made++
                onItemRemoved: words.made--
                model: [sheet.tr("Drag to move"), sheet.tr("Drag a corner to resize"), sheet.tr("Arrow keys move the selected widget by one cell"),
                        sheet.tr("Shift + arrows resize"), sheet.tr("Delete removes"), sheet.tr("Esc finishes")]
                Item {
                    id: keyWord
                    required property int index
                    required property string modelData
                    readonly property real wide: Math.min(Math.ceil(said.implicitWidth), words.width)
                    readonly property Item next: words.made > index + 1 ? keyWords.itemAt(index + 1) : null
                    objectName: "keyWord"
                    width: wide + (index < keyWords.count - 1 ? Math.min(dot.implicitWidth, words.width - wide) : 0)
                    height: Math.max(16, said.implicitHeight)
                    Label { id: said; host: sheet.look; kind: "caption"; color: sheet.look.t.hi; width: keyWord.wide; elide: Text.ElideRight; text: keyWord.modelData }
                    Label {
                        id: dot
                        objectName: "dot"
                        host: sheet.look; kind: "caption"; color: sheet.look.t.hi
                        x: keyWord.wide
                        visible: keyWord.next !== null && keyWord.next.y === keyWord.y
                        text: "\u00a0\u00a0·\u00a0\u00a0"
                    }
                }
            }
        }
    }
    AddPanel {
        id: panel
        objectName: "panel"
        editor: sheet
        room: sheet.height - sheet.dockRoom - 24
        readonly property real place: sheet.look.px(sheet.panelLeft ? 12 : sheet.width - 12 - width)
        x: place + sheet.look.px((sheet.panelLeft ? -1 : 1) * slide.value * (width + 24))
        opacity: slide.fade
        y: sheet.look.px(12)
    }
    // The widget on its way out of the panel.
    WidgetPreview {
        id: ghost
        objectName: "ghost"
        visible: sheet.adding !== null
        entry: sheet.adding ? sheet.adding.entry : null
        size: sheet.adding ? sheet.adding.size : "S"
        dark: sheet.dark
        tr: sheet.tr
        Rectangle {
            anchors.fill: parent
            anchors.margins: -sheet.look.px(4)
            radius: 24
            color: "transparent"
            border.width: sheet.look.px(2)
            border.color: sheet.look.t.focus
        }
    }
}
