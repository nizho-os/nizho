// Keeps the widgets where the person put them, for each screen size, and finds places for them on a size that is new
// (Places.js says how). Plasma keeps places per size too, but from the top left only, and on a new size it can leave
// a widget off the screen until the next sign-in.
import QtQuick
import "EditGrid.js" as Grid
import "Places.js" as Places

Item {
    id: keeper

    // The item the widgets stand on, and the size of the screen ("1440x900").
    property Item layout
    property string size
    property int dockTop: 0
    // What was written down, and a wish to write.
    property string saved
    signal keep(string text)
    // Whether the places are ours to keep (not while the Dot style's tiles are there).
    property var ours: function () { return true }
    // The widgets: [{ id, item, width, height }], in the size they are drawn in.
    property var cards: function () { return [] }
    // Puts widgets in their places: [{ item, rect }].
    property var put: function (list) { }
    // Where the files on the desktop are, and whether Plasma has read them yet.
    property var files: function () { return [] }
    property bool filesReady: true
    property int waits: 0

    // The numbers of the widgets that have no room on this screen. They are not shown until there is room.
    property var away: []
    property var placed: ({})
    // From a change of the screen until the widgets stand in their places again.
    property bool settling: true
    readonly property var area: ({ width: layout ? layout.width : 0, height: layout ? layout.height - dockTop : 0 })

    function carried() {
        return layout.carrying === true || layout.editMode === true || cards().some(function (c) { return c.item.editMode === true })
    }
    function changed() { settling = true; waits = 0; look.stop(); settle.restart() }
    onSizeChanged: changed()
    onDockTopChanged: changed()
    onLayoutChanged: changed()
    Connections {
        target: keeper.layout
        ignoreUnknownSignals: true
        function onWidthChanged() { keeper.changed() }
        function onHeightChanged() { keeper.changed() }
        function onRelayoutLockChanged() { keeper.changed() }
        function onChildrenChanged() {
            watch.refresh(); look.restart()
            // The desktop started with the Dot style's tiles on it: once they are gone the places are ours to keep again.
            if (keeper.settling)
                settle.restart()
        }
    }
    // After Plasma's own arranging, which waits 100 ms.
    Timer { id: settle; interval: 300; onTriggered: keeper.arrange() }

    function plain(c) { return { id: c.id, x: c.item.x, y: c.item.y, width: c.width || c.item.width, height: c.height || c.item.height } }
    function arrange() {
        if (!ours())
            miss()
        if (!layout || !ours() || size === "" || layout.width <= 0 || area.height <= 0 || layout.relayoutLock === true)
            return
        if (carried()) {
            settle.restart()
            return
        }
        // Plasma starts with a desktop as high as the screen, and the top bar takes its part a moment later. New places are
        // only written down after that, or they would be off by the bar. At most 20 seconds, for a desktop without a bar.
        if (Places.parse(saved).missed && layout.height >= Number(size.split("x")[1]) && ++waits <= 66) {
            settle.restart()
            return
        }
        // At most 3 seconds.
        if (!filesReady && ++waits <= 10) {
            settle.restart()
            return
        }
        var list = cards(), state = Places.parse(saved)
        watch.refresh()
        if (Places.latest(state).length === 0) {
            // The first time: a layout made before this is taken over as it stands.
            away = []
            settling = false
            remember()
            return
        }
        var where = Places.arrange(state, size, list.map(plain), area, layout.height, files())
        if (state.missed) {
            // What the person moved in the meantime stays there.
            state = Places.caughtUp(state, size, list.map(plain), where, area, layout.height) || { sizes: state.sizes }
            where = Places.arrange(state, size, list.map(plain), area, layout.height, files())
            keep(JSON.stringify(state))
        }
        var moves = [], gone = []
        list.forEach(function (c) {
            var r = where[c.id]
            c.item.visible = r !== null
            if (!r)
                gone.push(c.id)
            else if (Math.abs(r.x - c.item.x) + Math.abs(r.y - c.item.y) + Math.abs(r.width - c.item.width) + Math.abs(r.height - c.item.height) > 0.5)
                moves.push({ item: c.item, rect: r })
        })
        away = gone
        if (moves.length > 0)
            put(moves)
        see()
        settling = false
    }
    // The places are not ours for a while. It is written down, because Plasma can start anew before they are again.
    function miss() {
        var state = Places.parse(saved)
        if (state.missed || Places.latest(state).length === 0)
            return
        state.missed = true
        keep(JSON.stringify(state))
    }
    // What stands where, as far as this knows.
    function see() {
        var now = {}
        cards().forEach(function (c) { now[c.id] = plain(c) })
        placed = now
    }
    function remember() {
        if (settling || !ours())
            return
        var shown = cards().filter(function (c) { return away.indexOf(c.id) < 0 })
        see()
        var text = JSON.stringify(Places.remember(Places.parse(saved), size, shown.map(plain), away, area))
        if (text !== saved)
            keep(text)
    }

    // Where a widget goes that somebody has just put on files; null when it covers none, or when there is no other place.
    function beside(card) {
        var all = files(), n = plain(card)
        if (!all.some(function (f) { return Grid.overlaps(n, f) }))
            return null
        var others = cards().filter(function (c) { return c.id !== card.id && c.item.visible }).map(plain)
        return Grid.nearest(n, area, others, all, true)
    }

    // A widget was moved, added or removed, here or by Plasma's own means.
    Timer {
        id: look
        interval: 600
        onTriggered: {
            if (!keeper.ours())
                keeper.miss()
            if (keeper.settling || !keeper.layout || !keeper.ours())
                return
            if (keeper.carried()) {
                restart()
                return
            }
            var known = Object.keys(keeper.placed).length, back = [], moved = false
            keeper.cards().forEach(function (c) {
                var p = keeper.placed[c.id], n = keeper.plain(c)
                known--
                if (!p || Math.abs(p.x - n.x) > 8 || Math.abs(p.y - n.y) > 8 || p.width !== n.width || p.height !== n.height) {
                    var clear = keeper.beside(c)
                    if (clear)
                        back.push({ item: c.item, rect: clear })
                    moved = true
                } else if (p.x !== n.x || p.y !== n.y)
                    back.push({ item: c.item, rect: p })   // Plasma rounded the place to its own cells
            })
            if (back.length > 0)
                keeper.put(back)
            if (moved || known !== 0)
                keeper.remember()
        }
    }
    Instantiator {
        id: watch
        property var items: []
        function refresh() { items = keeper.layout ? Array.from(keeper.layout.children) : [] }
        model: items
        Connections {
            required property var modelData
            target: modelData
            function onXChanged() { if (!keeper.settling) look.restart() }
            function onYChanged() { if (!keeper.settling) look.restart() }
        }
    }
}
