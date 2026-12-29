import QtQuick
import QtQuick.Window
import Nizho.Ribbon
import "Motion.js" as Motion
import "Ribbon.js" as Ribbon

// The app menu: the strings and icons of the org.nizho.dock prototype, in the dock's colours. It is a full-screen,
// transparent layer window (an xdg popup on a layer surface was put at the wrong x by KWin), so a click anywhere outside the
// menu closes it, and it takes the keyboard while it is open: Up and Down move, Enter or Space picks, Esc closes.
// Created on first use (see Dock.qml), so it costs nothing until a menu is opened.
Window {
    id: mw
    required property var dock
    property int slot: -1
    property int current: -1
    property bool trashMode: false
    property bool emptyArmed: false     // the first click on Empty Trash only asks; the second one empties
    readonly property var it: slot >= 0 ? dock.taskAt(slot) : null
    readonly property real sz: dock.sizeFactor
    readonly property real dpr: dock.dpr
    color: "transparent"
    flags: Qt.FramelessWindowHint
    visible: false
    screen: dock.screen   // the dock's own screen, with several of them
    width: dock.screen ? dock.screen.width : 1280
    height: dock.screen ? dock.screen.height : 800

    // rows: { text, icon, action, check } ; a null row is the divider
    property var rows: []
    function rebuildTrash() {
        var r = [], armed = mw.emptyArmed   // the action keeps the state it was built with: closing the menu clears it
        r.push({ text: qsTr("Open"), icon: "folder-open", act: function () { Host.openTrash() } })
        // the dots mean it asks first: emptying deletes the files for good. An empty Trash greys the row out and the keys skip it.
        r.push({ text: armed ? qsTr("Delete files for good") : qsTr("Empty Trash\u2026"), icon: "trash-empty", keep: !armed, off: !dock.trashFull,
                     act: function () { if (armed) { Host.emptyTrash() } else { mw.emptyArmed = true; mw.rebuildTrash() } } })
        rows = r
    }
    function openForTrash() {
        trashMode = true; slot = -1; emptyArmed = false; rebuildTrash(); current = -1
        Host.placeFullScreen(mw)
        visible = true
        if (Host.testHooks) grabT.restart()
        Host.log("menu", { "trash": true, "rows": rows.length })
    }
    function rebuild() {
        var d = dock, r = [], slot = mw.slot   // the actions keep this slot: the menu clears its own when it closes
        r.push({ text: qsTr("Open new window"), icon: "window-new", act: function () { d.newWindow(slot) } })
        r.push({ text: d.isPinned(slot) ? qsTr("Remove from dock") : qsTr("Keep in dock"), icon: d.isPinned(slot) ? "window-unpin" : "window-pin", act: function () { d.togglePin(slot) } })
        if (it && it.running)
            r.push({ text: it.model.ChildCount > 1 ? qsTr("Close all windows") : qsTr("Close"), icon: "window-close", act: function () { d.closeApp(slot) } })
        r.push(null)
        r.push({ text: qsTr("Light dock"), icon: "", check: true, checked: Host.theme === "light", act: function () { Host.setLight(Host.theme !== "light") } })
        r.push({ text: qsTr("Hide dock automatically"), icon: "", check: true, checked: Host.autoHide, act: function () { Host.setAutoHide(!Host.autoHide) } })
        rows = r
    }
    function openFor(i) {
        trashMode = false; slot = i; rebuild(); current = -1
        Host.placeFullScreen(mw)
        visible = true
        if (Host.testHooks) grabT.restart()
        Host.log("menu", { "rows": rows.length, "x": mx, "y": my, "w": mw_, "h": mh })
    }
    function close() { Host.log("menuClose", {}); visible = false; slot = -1; trashMode = false; emptyArmed = false }
    function pick(i) {
        var r = rows[i]; Host.log("menuPick", { "i": i, "text": r ? r.text : "" })
        if (r && r.act && !r.off) { if (r.keep) r.act(); else { close(); r.act() } }
    }

    readonly property real mw_: Math.round((trashMode ? 200 : 240) * sz)
    readonly property real pad: Math.round(6 * sz)
    readonly property real rowH: Math.round(32 * sz)
    readonly property real sepH: Math.round(9 * sz)
    readonly property real mh: {
        var h = 2 * pad
        for (var i = 0; i < rows.length; i++) h += rows[i] ? rowH : sepH
        return h
    }
    readonly property real mx: Math.max(8, Math.min(width - mw_ - 8, Math.round(trashMode ? dock.lay.trashCx + Math.round(40 * sz) - mw_ : (it ? it.cx : width / 2) - mw_ / 2)))
    readonly property real my: height - (dock.dockH - dock.lay.top) - Math.round(10 * sz) - mh

    // a click outside the menu closes it
    MouseArea { anchors.fill: parent; acceptedButtons: Qt.AllButtons; onPressed: mw.close() }
    Timer { id: grabT; interval: 300; onTriggered: Host.grabWhen(mw, "menu") }   // test builds only
    // The row that is picked with the arrow keys holds the focus and hands its keys back, so a screen reader says it.
    function focusRow() { var r = current >= 0 ? rowView.itemAt(current) : null; (r || keys).forceActiveFocus() }
    onCurrentChanged: focusRow()
    onRowsChanged: Qt.callLater(focusRow)
    Item {
        id: keys
        anchors.fill: parent
        focus: true
        Accessible.role: Accessible.PopupMenu
        Accessible.name: mw.trashMode ? qsTr("Trash") : (mw.it ? mw.it.model.AppName || "" : "")
        Accessible.focusable: true
    Keys.onPressed: function (e) {
            var n = rows.length
            function step(d) { var k = current; do { k = (k + d + n) % n } while (!rows[k] || rows[k].off); current = k }
            if (e.key === Qt.Key_Escape) mw.close()
            else if (e.key === Qt.Key_Down) step(1)
            else if (e.key === Qt.Key_Up) step(-1)
            else if ((e.key === Qt.Key_Return || e.key === Qt.Key_Enter || e.key === Qt.Key_Space) && current >= 0) mw.pick(current)
            else return
            e.accepted = true
        }
    }

    Rectangle {
        id: panel
        x: mw.mx; y: mw.my
        width: mw.mw_; height: mw.mh
        radius: Math.round(12 * mw.sz)
        color: mw.dock.pal.menu
        border.color: mw.dock.pal.menuedge
        border.width: 1
        MouseArea { anchors.fill: parent }   // clicks on the padding do not close it
        Column {
            x: mw.pad; y: mw.pad
            width: parent.width - 2 * mw.pad
            Repeater {
                id: rowView
                model: mw.rows
                delegate: Item {
                    id: row
                    required property int index
                    required property var modelData
                    width: parent.width
                    height: modelData ? mw.rowH : mw.sepH
                    Accessible.role: !modelData ? Accessible.Separator : modelData.check ? Accessible.CheckBox : Accessible.MenuItem
                    Accessible.name: modelData ? modelData.text : ""
                    Accessible.checked: !!modelData && modelData.checked === true
                    Accessible.focusable: !!modelData && !modelData.off
                    Accessible.onPressAction: mw.pick(index)
                    Keys.forwardTo: [keys]
                    Rectangle {   // divider
                        visible: !row.modelData
                        // Whole screen pixels, on one: the window's corner is one, the row can stand between two.
                        readonly property real rowTop: panel.y + mw.pad + row.y
                        // Sized in screen pixels and scaled back: without OpenGL, Qt draws a height like 2/3 one pixel larger.
                        readonly property real thick: Ribbon.edgeOf(mw.dpr)
                        scale: 1 / mw.dpr; transformOrigin: Item.TopLeft
                        x: Math.round(12 * mw.sz) - mw.pad; width: Math.round((parent.width - 2 * x) * mw.dpr); height: Math.round(thick * mw.dpr)
                        y: Math.round((rowTop + (row.height - thick) / 2) * mw.dpr) / mw.dpr - rowTop
                        color: mw.dock.pal.sep
                    }
                    Rectangle {   // hover / keyboard highlight
                        visible: !!row.modelData && !row.modelData.off && (ma.containsMouse || mw.current === row.index)
                        anchors.fill: parent
                        radius: Math.round(6 * mw.sz)
                        color: mw.dock.pal.plate
                    }
                    TaskIcon {
                        visible: !!row.modelData && row.modelData.icon !== ""
                        icon: row.modelData ? row.modelData.icon : ""
                        tint: mw.dock.pal.ink
                        opacity: row.modelData && row.modelData.off ? 0.4 : 1
                        drawn: 16 * mw.sz
                        plate: 16 * mw.sz
                        dpr: mw.dpr
                        width: box; height: box
                        x: Math.round(14 * mw.sz) - mw.pad; anchors.verticalCenter: parent.verticalCenter
                    }
                    Text {
                        visible: !!row.modelData
                        x: Math.round(40 * mw.sz) - mw.pad; anchors.verticalCenter: parent.verticalCenter
                        text: row.modelData ? row.modelData.text : ""
                        textFormat: Text.PlainText
                        color: mw.dock.pal.ink
                        opacity: row.modelData && row.modelData.off ? 0.4 : 1
                        font.pixelSize: Math.round(13 * mw.sz); font.weight: Font.Medium
                    }
                    Image {   // the check box of a toggle row: a square, and a filled one with a tick (Phosphor)
                        readonly property bool on: !!row.modelData && row.modelData.checked === true
                        readonly property int px: Math.round(16 * mw.sz)
                        visible: !!row.modelData && row.modelData.check === true
                        x: parent.width - Math.round(14 * mw.sz) + mw.pad - px
                        y: Math.round((parent.height - px) / 2)
                        width: px; height: px; sourceSize: Qt.size(px * mw.dpr, px * mw.dpr); smooth: false
                        source: "image://dock/" + (on ? "box-checked/" : "box/") + String(on ? mw.dock.pal.focus : mw.dock.pal.ink2).slice(1)
                    }
                    MouseArea {
                        id: ma
                        anchors.fill: parent
                        enabled: !!row.modelData && !row.modelData.off
                        hoverEnabled: true
                        onClicked: mw.pick(row.index)
                    }
                }
            }
        }
    }
}
