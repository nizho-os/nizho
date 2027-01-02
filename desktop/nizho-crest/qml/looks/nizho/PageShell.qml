import QtQuick

// The shell as a page and the strip see it. They are always laid out in the sizes of the full panel (`geo` is that of the
// drawing, or of a narrow screen) and Frame.qml draws them `unit` times as large, so one device pixel is a longer step
// for them: `dpr`. Everything else is the window's own. A name that a page uses has to be here.
Item {
    id: inner
    visible: false
    property var win                                   // Shell.qml
    readonly property real unit: win.geo.unit
    readonly property bool small: unit < 1             // Rect.qml and Painted.qml draw in device pixels then
    readonly property var geo: win.geo.page
    readonly property real dpr: win.dpr * unit

    readonly property var look: win.look
    readonly property var host: win.host
    readonly property var media: win.media
    readonly property var clips: win.clips
    readonly property var shelf: win.shelf
    readonly property var projects: win.projects
    readonly property var computer: win.computer
    readonly property var countdown: win.countdown
    readonly property var page: win.page
    readonly property var playing: win.playing
    readonly property int openPage: win.openPage
    readonly property bool wantOpen: win.wantOpen
    readonly property bool unfolded: !!win.unfolded
    readonly property bool barButton: win.barButton
    readonly property bool barKept: win.barKept
    readonly property bool reduced: win.reduced
    readonly property real frameS: win.frameS
    readonly property real slow: win.slow
    readonly property string dragged: win.dragged
    readonly property string dropped: win.dropped
    function showPage(n) { win.showPage(n) }
    function closePanel() { win.closePanel() }

    // written from both sides
    property bool keyboardUsed: false
    onKeyboardUsedChanged: win.keyboardUsed = keyboardUsed
    Component.onCompleted: keyboardUsed = win.keyboardUsed
    Connections { target: inner.win; function onKeyboardUsedChanged() { inner.keyboardUsed = inner.win.keyboardUsed } }
    // the controls under the pointer here, among those of the window
    property int overControls: 0
    property int counted: 0
    onOverControlsChanged: { win.overControls += overControls - counted; counted = overControls }
}
