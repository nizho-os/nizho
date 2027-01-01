pragma Singleton
// What stands in front of the desktop, once for all widgets of the shell: whether an app is in front, whether a
// window covers a whole screen, and whether the screen is locked. A widget that nobody can see stops its ticks.
//
// plasma-api: org.kde.taskmanager TasksModel groupMode sortMode filterByVirtualDesktop virtualDesktop filterMinimized
// plasma-api: org.kde.taskmanager VirtualDesktopInfo currentDesktop
// plasma-api-roles: org.kde.taskmanager AbstractTasksModel IsActive IsMaximized IsFullScreen ScreenGeometry
// plasma-api: org.kde.plasma.workspace.dbus SignalWatcher busType service path iface
//
// SPDX-License-Identifier: GPL-3.0-or-later

import QtQuick
import org.kde.kirigami as Kirigami
import org.kde.taskmanager as TaskManager
import org.kde.plasma.workspace.dbus as DBus
import "DesktopMath.js" as DesktopMath

QtObject {
    id: state

    property bool locked: false
    // True from the moment an app has the focus until the desktop has it, or no window is left on this desktop.
    // A menu or panel of the shell takes the focus without either, so it changes nothing.
    property bool appInFront: false
    // The desktop itself has the focus: a widget reports its own window here (WidgetScene.qml).
    property bool desktopFocused: false

    // Screens hidden behind one window: [{ x, y }].
    property var covered: []

    function showing(screenX, screenY) {
        return !locked && !covered.some(function (c) { return c.x === screenX && c.y === screenY })
    }

    function recount() {
        var list = []
        for (var i = 0; i < rows.count; i++) {
            var o = rows.objectAt(i)
            if (o)
                list.push({ active: o.active, whole: o.maximized || o.fullScreen, x: o.screen.x, y: o.screen.y })
        }
        covered = DesktopMath.covered(list)
        appInFront = DesktopMath.inFront(appInFront, list, desktopFocused)
    }
    onDesktopFocusedChanged: recount()

    // The wallpaper's main colour, "#rrggbb", by desktop (containment id): the receded cards take its hue. The
    // picture is looked at once for all widgets of a desktop, at 128 x 128, again when they recede later on (the
    // wallpaper changes with the time of day), and soon after another one is chosen: WidgetScene.qml sees that.
    property var wallpaperColours: ({})
    property var lookedAt: ({})
    readonly property int lookAgainAfter: 60000
    function forget(containment) { delete lookedAt[containment] }
    function lookAt(containment, item, now, gap) {
        if (!item || now - (lookedAt[containment] ?? -Infinity) < (gap ?? lookAgainAfter))
            return false
        lookedAt[containment] = now
        looker.createObject(state, { containment: containment, source: item })
        return true
    }
    function saw(containment, colour) {
        var all = Object.assign({}, wallpaperColours)
        all[containment] = String(colour)
        wallpaperColours = all
    }
    property Component looker: Component {
        Kirigami.ImageColors {
            property int containment
            onPaletteChanged: {
                if (palette.length > 0)
                    state.saw(containment, dominant)
                destroy()
            }
        }
    }

    property QtObject desktops: TaskManager.VirtualDesktopInfo {}
    property QtObject tasks: TaskManager.TasksModel {
        groupMode: TaskManager.TasksModel.GroupDisabled
        sortMode: TaskManager.TasksModel.SortDisabled
        filterByVirtualDesktop: true
        virtualDesktop: state.desktops.currentDesktop
        // Named for what it drops: minimised windows are left out.
        filterMinimized: true
    }
    property Instantiator rows: Instantiator {
        model: state.tasks
        delegate: QtObject {
            required property var model
            readonly property bool active: model.IsActive === true
            readonly property bool maximized: model.IsMaximized === true
            readonly property bool fullScreen: model.IsFullScreen === true
            readonly property rect screen: model.ScreenGeometry
            onActiveChanged: Qt.callLater(state.recount)
            onMaximizedChanged: Qt.callLater(state.recount)
            onFullScreenChanged: Qt.callLater(state.recount)
            onScreenChanged: Qt.callLater(state.recount)
        }
        onObjectAdded: Qt.callLater(state.recount)
        onObjectRemoved: Qt.callLater(state.recount)
    }
    property QtObject lock: DBus.SignalWatcher {
        busType: DBus.BusType.Session
        service: "org.freedesktop.ScreenSaver"; path: "/ScreenSaver"; iface: "org.freedesktop.ScreenSaver"
        signal dbusActiveChanged(active: bool)
        onDbusActiveChanged: (active) => { state.locked = Boolean(active) }
    }
}
