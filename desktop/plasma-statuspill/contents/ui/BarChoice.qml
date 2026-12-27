// How this top bar hides is the panel's own setting, the one Plasma's panel settings change. This sets it
// from inside plasmashell, on the panel this bar is in, when a new choice arrives from Settings or Crest
// (BarChoice.js), and notes what is in use for Settings. A desktop script is not used: reading or writing a
// panel that has no view, from a script, can crash plasmashell.
// "Hidden" is our own rule (BarChoice.js): the task manager's list of this screen's windows says when one
// fills the screen, and only then the panel is put on "dodge windows". Told by the list, never asked on a timer.
import QtCore
import QtQuick
import QtQuick.Window
import Qt.labs.folderlistmodel
import org.kde.plasma.plasmoid
import org.kde.plasma.core as PlasmaCore
import org.kde.plasma.plasma5support as P5Support
import org.kde.taskmanager as TaskManager
import "BarChoice.js" as B

Item {
    id: choice
    readonly property var panel: Window.window
    readonly property string screenName: Screen.name
    readonly property bool here: Plasmoid.location === PlasmaCore.Types.TopEdge
        && !!panel && panel.visibilityMode !== undefined && screenName !== ""
    readonly property int mode: here ? panel.visibilityMode : -1
    property bool ready: false   // the folder is there; a list of a missing folder would be of another one
    property int writes: 0
    property bool filled: false   // a maximised or full-screen window is on this screen, on this desktop
    property bool holds: false    // the rule has set the panel at least once since the start
    property string noted: ""
    // As every widget: programs start through the helper, which keeps what they print small.
    readonly property string shellRun: "/usr/libexec/nizho-shell-run "

    onHereChanged: soon()
    onScreenNameChanged: { noted = ""; soon() }
    onModeChanged: {
        var c = Plasmoid.configuration
        if (holds && c.barOurs && !B.ours(true, mode, filled)) c.barOurs = false   // changed in Plasma: that stands
        note()
    }
    onFilledChanged: hold()
    function hold() {
        if (!here || !ready || !Plasmoid.configuration.barOurs) return
        holds = true
        var want = B.held(filled)
        if (panel.visibilityMode !== want) panel.visibilityMode = want
    }
    function look() {
        var rows = [], T = TaskManager.AbstractTasksModel
        for (var i = 0; i < tasks.count; i++) {
            var at = tasks.index(i, 0)
            rows.push({ max: tasks.data(at, T.IsMaximized) === true, full: tasks.data(at, T.IsFullScreen) === true,
                        min: tasks.data(at, T.IsMinimized) === true })
        }
        filled = B.fills(rows)
    }
    // Later, never inside the signal: the view may still be reading its own settings.
    function soon() { Qt.callLater(apply) }
    function apply() {
        if (!here || !ready || files.status !== FolderListModel.Ready) return
        var names = []
        for (var i = 0; i < files.count; i++) names.push(files.get(i, "fileName"))
        var c = Plasmoid.configuration
        var r = B.decide(names, screenName, { all: c.barSeenAll, screen: c.barSeenScreen, was: c.barWas },
                         B.said(c.barOurs, panel.visibilityMode))
        c.barSeenAll = r.seen.all
        c.barSeenScreen = r.seen.screen
        c.barWas = r.seen.was
        if (r.mode >= 0) {
            c.barOurs = r.mode === B.DODGE
            if (!c.barOurs) panel.visibilityMode = r.mode
        }
        hold()
        note()
    }
    // What is in use, for Settings. Written only when it changes.
    function note() {
        if (mode < 0) return
        var say = B.word(B.said(Plasmoid.configuration.barOurs, mode))
        if (say === noted) return
        noted = say
        run.connectSource(shellRun + "read 5 sh -c 'd=\"$XDG_RUNTIME_DIR/nizho-bar\"; mkdir -p \"$d\" && printf %s " + say
            + " > \"$d/is-" + B.safe(screenName) + "\"' # " + (++writes))
    }

    P5Support.DataSource {
        id: run
        engine: "executable"
        onNewData: (source, data) => {
            disconnectSource(source)
            if (source.indexOf("# folder") >= 0) choice.ready = true
        }
    }
    Component.onCompleted: run.connectSource(shellRun + "read 5 sh -c 'mkdir -p \"${XDG_CONFIG_HOME:-$HOME/.config}/nizho-bar\"' # folder")

    FolderListModel {
        id: files
        folder: choice.ready ? StandardPaths.writableLocation(StandardPaths.GenericConfigLocation) + "/nizho-bar" : ""
        nameFilters: ["all-*", "screen-*"]
        showDirs: false
        onStatusChanged: choice.soon()
        onCountChanged: choice.soon()
    }
    TaskManager.VirtualDesktopInfo { id: desktops }
    TaskManager.ActivityInfo { id: activities }
    TaskManager.TasksModel {
        id: tasks
        screenGeometry: Plasmoid.containment ? Plasmoid.containment.screenGeometry : Qt.rect(0, 0, 0, 0)
        virtualDesktop: desktops.currentDesktop
        activity: activities.currentActivity
        filterByScreen: true
        filterByVirtualDesktop: true
        filterByActivity: true
        filterMinimized: true
        groupMode: TaskManager.TasksModel.GroupDisabled
        sortMode: TaskManager.TasksModel.SortDisabled
        onCountChanged: choice.look()
        onDataChanged: choice.look()
        onModelReset: choice.look()
        Component.onCompleted: choice.look()
    }
    Connections {
        target: files
        function onRowsInserted() { choice.soon() }
        function onModelReset() { choice.soon() }
        function onDataChanged() { choice.soon() }
    }
}
