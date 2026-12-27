// Edit mode's place in the desktop: the "Edit widgets" entry of the desktop's menu, and the layer it opens.
// main.qml loads this through a Loader of its own, so a fault in here leaves the desktop as it is.
import QtQuick
import org.kde.kwindowsystem
import org.kde.kirigami as Kirigami
import org.kde.plasma.core as PlasmaCore
import org.kde.plasma.plasmoid
import org.kde.plasma.workspace.dbus as DBus
import org.nizho.widgets as Widgets
import "Catalog.js" as Catalog
import "EditGrid.js" as Grid

Item {
    id: edit

    // The desktop (ContainmentItem) and its AppletsLayout; set by main.qml.
    property Item desktop
    property Item appletsLayout
    property bool active: false

    // The Dot style brings its own tiles on another grid, and is changed in Settings.
    function hasDotTiles() { return applets().some(function (i) { return pluginOf(i).indexOf("org.nizho.dot") === 0 }) }
    function pluginOf(item) { return item.applet && item.applet.plasmoid ? String(item.applet.plasmoid.pluginName) : "" }
    function applets() {
        var out = [], all = appletsLayout ? appletsLayout.children : []
        for (var i = 0; i < all.length; i++)
            if (all[i].applet && all[i].applet.plasmoid && !all[i].applet.plasmoid.destroyed)
                out.push(all[i])
        return out
    }
    function words(s, a, b) { return b !== undefined ? i18n(s, a, b) : a !== undefined ? i18n(s, a) : i18n(s) }

    function start() {
        if (active || !desktop || !appletsLayout || Plasmoid.immutable)
            return
        Plasmoid.containment.corona.editMode = false
        KWindowSystem.showingDesktop = true
        board.refresh()
        active = true
    }
    function stop() {
        if (!active)
            return
        // What is being dragged goes back to where it was.
        if (sheet.item)
            sheet.item.putBack()
        active = false
        board.entries = []
        appletsLayout.save()
        keeper.remember()
        KWindowSystem.showingDesktop = false
    }

    PlasmaCore.Action {
        id: action
        text: i18nc("@action:inmenu edits the widgets on the desktop", "Edit widgets")
        icon.name: "view-grid-symbolic"
        onTriggered: edit.start()
    }
    PlasmaCore.Action { id: line; isSeparator: true }
    function offer() { action.visible = !Plasmoid.immutable && !hasDotTiles(); line.visible = action.visible }
    Component.onCompleted: {
        Plasmoid.contextualActions.push(action)
        Plasmoid.contextualActions.push(line)
        Plasmoid.contextualActionsAboutToShow.connect(offer)
        // Tells nizho-desktop-guard that the desktop has loaded.
        runner.run("read 5 touch \"$XDG_RUNTIME_DIR/nizho-desktop-loaded\"")
    }
    Widgets.RunCommand { id: runner }

    QtObject {
        id: board
        property var entries: []
        readonly property int waiting: keeper.away.length
        function files() { return there.taken() }

        function refresh() {
            entries = edit.applets().filter(function (i) { return keeper.away.indexOf(i.applet.plasmoid.id) < 0 }).map(function (item) {
                var p = item.applet.plasmoid, id = edit.pluginOf(item)
                var sizes = Catalog.sizesOf(id)
                return { id: p.id, item: item, plugin: id, name: p.title, sizes: sizes,
                         size: sizes.length > 0 ? (sizes.indexOf(p.configuration.size) >= 0 ? p.configuration.size : "S") : "" }
            })
        }
        function lift(item) { edit.appletsLayout.releaseSpace(item); item.z = 1; edit.appletsLayout.carrying = true }
        function move(item, x, y) { item.x = x; item.y = y }
        function place(item, r) { placeAll([{ item: item, rect: r }]) }
        function placeAll(list) {
            // Not animated: the layout reads the place at once.
            edit.appletsLayout.carrying = true
            list.forEach(function (m) { edit.appletsLayout.releaseSpace(m.item) })
            list.forEach(function (m) {
                var item = m.item, r = m.rect
                item.width = r.width; item.height = r.height
                item.x = r.x; item.y = r.y
                item.z = 0
                edit.appletsLayout.positionItem(item)
                // Plasma's layout counts in 8 px from the top left; at the right and at the bottom the place can lie between.
                item.x = r.x; item.y = r.y
            })
            edit.appletsLayout.carrying = false
            edit.appletsLayout.save()
        }
        function resize(entry, size, r) {
            entry.item.applet.plasmoid.configuration.size = size
            // The card tells the layout its new smallest size first.
            Qt.callLater(function () { board.place(entry.item, r); board.refresh() })
        }
        // Where the removed widgets were: Plasma's Undo brings one back lower, by the height of the top bar.
        property var removed: ({})
        function remove(item) {
            removed[item.applet.plasmoid.id] = Qt.rect(item.x, item.y, item.width, item.height)
            entries = entries.filter(function (e) { return e.item !== item })
            item.applet.plasmoid.internalAction("remove").trigger()
        }
        function putBackUndone() {
            edit.applets().forEach(function (item) {
                var r = removed[item.applet.plasmoid.id]
                if (!r)
                    return
                delete removed[item.applet.plasmoid.id]
                place(item, r)
            })
        }
        // The places of the widgets that Plasma is making: it rounds them to its own cells.
        property var making: []
        function putNew() {
            if (making.length === 0)
                return
            var list = [], now = Date.now()
            making = making.filter(function (m) { return now - m.since < 3000 })
            edit.applets().sort(function (a, b) { return a.applet.plasmoid.id - b.applet.plasmoid.id }).forEach(function (item) {
                var id = item.applet.plasmoid.id
                var at = making.findIndex(function (m) { return m.plugin === edit.pluginOf(item) && id > m.after })
                if (at < 0)
                    return
                list.push({ item: item, rect: making.splice(at, 1)[0].rect })
                making.forEach(function (m) { m.after = Math.max(m.after, id) })
            })
            if (list.length > 0)
                placeAll(list)
        }
        function add(plugin, size, r) {
            making.push({ plugin: plugin, rect: r, since: Date.now(), after: Math.max.apply(null, [0].concat(edit.applets().map(function (i) { return i.applet.plasmoid.id }))) })
            // Plasma lets QML add a widget only through a drop, so this goes through Plasma's own script.
            DBus.SessionBus.asyncCall({
                service: "org.kde.plasmashell", path: "/PlasmaShell", iface: "org.kde.PlasmaShell", member: "evaluateScript",
                arguments: [new DBus.string("var w = desktopById(" + Plasmoid.containment.id + ").addWidget('" + plugin + "', "
                    + [r.x, r.y, r.width, r.height].join(", ") + "); w.currentConfigGroup = ['General']; w.writeConfig('size', '"
                    + size + "'); w.reloadConfig();")], signature: "(s)"
            })
        }
    }
    Connections {
        target: edit.appletsLayout
        function onChildrenChanged() { settle.restart() }
    }
    // A new widget's container comes before its content.
    Timer { id: settle; interval: 60; onTriggered: { board.putNew(); board.putBackUndone(); if (edit.active) board.refresh() } }
    Connections {
        target: KWindowSystem
        // A window came to the front: the editing ends.
        function onShowingDesktopChanged() { if (!KWindowSystem.showingDesktop) edit.stop() }
    }
    Connections {
        target: Widgets.DesktopState
        function onLockedChanged() { if (Widgets.DesktopState.locked) edit.stop() }
    }

    KeepPlaces {
        id: keeper
        layout: edit.appletsLayout
        size: edit.desktop ? Math.round(edit.desktop.screenGeometry.width) + "x" + Math.round(edit.desktop.screenGeometry.height) : ""
        dockTop: edit.desktop ? Grid.dockTop(edit.desktop.screenGeometry.height) : 0
        saved: Plasmoid.configuration.nizhoPlaces || ""
        onKeep: (text) => { Plasmoid.configuration.nizhoPlaces = text }
        ours: function () { return !edit.hasDotTiles() }
        cards: function () {
            return edit.applets().map(function (item) {
                var p = item.applet.plasmoid, sizes = Catalog.sizesOf(edit.pluginOf(item)), d = null
                if (sizes.length > 0)
                    d = Grid.dims(sizes.indexOf(p.configuration.size) >= 0 ? p.configuration.size : "S")
                return { id: p.id, item: item, width: d ? d.width : 0, height: d ? d.height : 0 }
            })
        }
        put: board.placeAll
        files: there.taken
        filesReady: there.ready
    }
    DesktopFiles {
        id: there
        view: edit.desktop && edit.desktop.folderViewLayer ? edit.desktop.folderViewLayer.view : null
        layout: edit.appletsLayout
        cards: function () {
            return edit.applets().filter(function (i) { return i.visible })
                .map(function (i) { return { x: i.x, y: i.y, width: i.width, height: i.height } })
        }
    }

    // Under the widgets and the files, over the wallpaper.
    Item {
        id: ground
        parent: edit.appletsLayout ? edit.appletsLayout.parent : edit
        z: -1
        anchors.fill: parent
    }
    Loader {
        id: sheet
        anchors.fill: parent
        active: edit.active
        focus: edit.active
        sourceComponent: EditLayer {
            focus: true
            desk: board
            floor: ground
            dark: Kirigami.ColorUtils.brightnessForColor(Kirigami.Theme.backgroundColor) === Kirigami.ColorUtils.Dark
            dockRoom: 88
            dockTop: Grid.dockTop(edit.desktop.screenGeometry.height)
            // Plasma's "Instant" speed gives 1 ms, not 0.
            still: Kirigami.Units.longDuration <= 1
            tr: edit.words
            onFinished: edit.stop()
            Component.onCompleted: start()
        }
    }
}
