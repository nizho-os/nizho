// The files on the desktop, as far as the widgets have to know of them. Plasma puts a new file into its first empty
// cell and does not look at widgets, so one that lands under a widget goes on to the next free cell in sight. Files that
// are there already are never moved. This needs unsorted files, which is how a new account starts (nizho-layout.js).
import QtQuick

Item {
    id: files

    // Plasma's FolderView, null on a desktop without files; and the item the widgets stand on.
    property Item view
    property Item layout
    // The rectangles of the widgets.
    property var cards: function () { return [] }

    readonly property Item grid: view && view.view ? view.view : null
    // Plasma's Positioner: which file is in which cell.
    readonly property var places: grid && grid.model && typeof grid.model.isBlank === "function" ? grid.model : null
    // Not while Plasma is still reading the folder (FolderModel.Listing is 2).
    readonly property bool ready: view === null || (places !== null && view.status !== 2)

    // The room a file takes in its cell, in the layout's pixels. The outermost pixels of a cell are always empty.
    function cell(i) {
        var stripe = Math.floor(i / view.perStripe), along = i % view.perStripe
        var down = view.flow === GridView.FlowTopToBottom, column = down ? stripe : along, row = down ? along : stripe
        var x = grid.effectiveLayoutDirection === Qt.RightToLeft ? grid.width - (column + 1) * view.cellWidth : column * view.cellWidth
        var p = grid.mapToItem(layout, x, row * view.cellHeight)
        return Qt.rect(p.x + 6, p.y + 6, view.cellWidth - 12, view.cellHeight - 12)
    }
    function taken() {
        var out = []
        if (places && layout && view.perStripe > 0)
            for (var i = 0; i < grid.count; i++)
                if (!places.isBlank(i))
                    out.push(cell(i))
        return out
    }

    // The names that were there at the last look; null before the first.
    property var known: null
    onPlacesChanged: { known = null; look.restart() }
    Connections {
        target: files.places
        ignoreUnknownSignals: true
        function onRowsInserted() { look.restart() }
        function onRowsRemoved() { look.restart() }
        function onDataChanged() { look.restart() }
    }
    Timer {
        id: look
        interval: 500
        onTriggered: {
            if (!files.places || !files.layout)
                return
            // A new file's name is typed in its cell.
            if (!files.ready || (files.view.editor && files.view.editor.targetItem))
                restart()
            else
                files.see()
        }
    }
    function see() {
        var before = known, now = {}, fresh = [], i
        for (i = 0; i < grid.count; i++) {
            if (places.isBlank(i))
                continue
            var name = String(places.data(places.index(i, 0), Qt.DisplayRole))
            now[name] = true
            if (before && !before[name])
                fresh.push(i)
        }
        known = now
        // Sorted files: Plasma decides where each one is.
        if (fresh.length === 0 || places.enabled !== true || !(view.perStripe > 0))
            return
        var over = cards()
        function hidden(i) {
            var c = cell(i)
            return over.some(function (r) { return r.x < c.x + c.width && c.x < r.x + r.width && r.y < c.y + c.height && c.y < r.y + r.height })
        }
        var stripes = Math.floor(view.flow === GridView.FlowTopToBottom ? grid.width / view.cellWidth : grid.height / view.cellHeight)
        var moves = [], to = 0
        fresh.filter(hidden).forEach(function (from) {
            while (to < stripes * view.perStripe && (!places.isBlank(to) || hidden(to)))
                to++
            if (to < stripes * view.perStripe)
                moves.push(from, to++)
        })
        if (moves.length > 0)
            places.move(moves)
    }
}
