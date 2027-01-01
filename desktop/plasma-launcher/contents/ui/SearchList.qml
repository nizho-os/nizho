/*
    What the launcher shows for the words typed: Nizho's own settings pages (SettingsPages.js), then the results of
    Plasma's search whose name or line underneath starts with each typed word (Match.js).

    Plasma's search changes its rows in hundreds of small steps while it answers. They are read as a whole, once the last
    step of a turn is in, and the view gets lines that are only added and taken away at the end.

    SPDX-License-Identifier: GPL-3.0-or-later
*/

import QtQuick
import org.kde.kitemmodels as KItemModels

import "Match.js" as Match
import "SettingsPages.js" as SettingsPages

QtObject {
    id: list

    // Plasma's search results, and the words they are for.
    property var source: null
    property string typed: ""

    // The results in the order they are shown: { key, display, description, decoration, favoriteId, page, row }.
    property var entries: []
    // One line for each entry, for the view.
    readonly property ListModel lines: ListModel {}

    // The line the keyboard is on, -1 for none, and where that result is after a change.
    property int chosen: -1
    signal moved(int to)

    // Old answers must not be opened for new words, so the rows are read again at once. The new answers follow.
    onTypedChanged: read()
    onSourceChanged: read()

    readonly property Connections changes: Connections {
        target: list.source
        ignoreUnknownSignals: true
        function onRowsInserted() { Qt.callLater(list.read) }
        function onRowsRemoved() { Qt.callLater(list.read) }
        function onRowsMoved() { Qt.callLater(list.read) }
        function onDataChanged() { Qt.callLater(list.read) }
        function onLayoutChanged() { Qt.callLater(list.read) }
        function onModelReset() { Qt.callLater(list.read) }
    }

    // "applications:org.x.desktop" and "/usr/share/applications/org.x.desktop" are the same program.
    function plainId(id) { return String(id || "").replace(/^applications:/, "").replace(/^.*\//, "").replace(/\.desktop(\?.*)?$/, "") }

    function found() {
        const own = SettingsPages.PAGES.map((page, i) => ({ page, fit: SettingsPages.fits(typed, page) })).filter(p => p.fit > 0)
            .map(p => ({ rank: p.fit === 2 ? 0 : 3, key: "page:" + p.page.name, display: p.page.name, description: SettingsPages.says(p.page),
                decoration: p.page.icon || "nizho-settings", favoriteId: "", page: p.page, row: -1 }))
        const names = source ? source.KItemModels.KRoleNames : null
        const theirs = []
        const typedPlain = Match.words(typed).join("")
        for (let row = 0; source && row < source.rowCount(); row++) {
            const at = source.index(row, 0)
            const said = role => source.data(at, names.role(role))
            const display = String(said("display") || "")
            const description = String(said("description") || "")
            if (!Match.shown(typed, display, description)) {
                continue
            }
            const favoriteId = String(said("favoriteId") || "")
            const id = plainId(favoriteId || said("url"))
            if (SettingsPages.TWINS.indexOf(id) >= 0) {
                continue
            }
            const plain = Match.words(display).join("")
            theirs.push({ rank: plain === typedPlain ? 1 : plain.startsWith(typedPlain) ? 2 : 4, key: "app:" + (id || display + "/" + description),
                display, description, decoration: said("decoration") || "", favoriteId, page: null, row })
        }
        // The same rank keeps the order of Plasma's search (sort is stable).
        return own.concat(theirs).sort((a, b) => a.rank - b.rank)
    }

    function read() {
        const key = chosen >= 0 && entries[chosen] ? entries[chosen].key : ""
        entries = Match.words(typed).length > 0 ? found() : []
        while (lines.count > entries.length) {
            lines.remove(lines.count - 1)
        }
        while (lines.count < entries.length) {
            lines.append({ line: lines.count })
        }
        if (key !== "" && entries.length > 0) {
            moved(Math.max(0, entries.findIndex(e => e.key === key)))
        }
    }
}
