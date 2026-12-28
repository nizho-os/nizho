// The "Add widgets" panel of edit mode: search, one row per widget with its sizes, and a preview to drag out.
import QtQuick
import org.nizho.ribbon
import "Catalog.js" as Catalog
import "EditGrid.js" as Grid

Rectangle {
    id: panel

    required property var editor
    readonly property var host: editor.look
    readonly property var t: host.t
    property real room: 900

    readonly property var found: Catalog.find(search.text, editor.tr)
    property int row: 0
    property string size: "M"
    readonly property var entry: found.length > 0 ? found[Math.min(row, found.length - 1)] : null
    readonly property var sizeNames: ({ S: editor.tr("Small"), M: editor.tr("Medium"), L: editor.tr("Large") })
    readonly property var preview: shown
    readonly property var stops: [search, list, done]
    readonly property bool focused: search.activeFocus || list.activeFocus || done.activeFocus
    onFocusedChanged: if (focused) editor.chosen = null

    // On a low screen the rows stand closer first, then the list scrolls.
    readonly property int rowPitch: Math.max(32, Math.min(44, Math.floor((room - 112 - bottomPart) / Catalog.widgets.length)))
    readonly property int bottomPart: 8 + 16 + 8 + (entry ? shown.implicitHeight : 0) + 12 + hint.height + 16
    readonly property int listHeight: Math.max(rowPitch * 2, Math.min(rowPitch * Math.max(1, found.length), Math.floor(room - 112 - bottomPart)))

    width: 384
    height: 112 + listHeight + bottomPart
    radius: 20
    color: t.sf
    border.width: host.px(1)
    border.color: t.edge

    function pick(index, wanted) {
        if (index < 0 || index >= found.length)
            return
        row = index
        var sizes = found[index].sizes
        size = sizes.indexOf(wanted) >= 0 ? wanted : sizes[sizes.length - 1]
        list.positionViewAtIndex(index, ListView.Contain)
    }
    function type(text) { search.forceActiveFocus(); search.insert(search.length, text) }
    function add() { if (entry) editor.addWidget(entry.plugin, size) }
    onFoundChanged: { row = 0; pick(0, size) }

    // The panel takes the pointer: nothing behind it is moved by accident.
    MouseArea { anchors.fill: parent; acceptedButtons: Qt.AllButtons; onWheel: (w) => { w.accepted = true } }

    Label { host: panel.host; kind: "strong"; x: panel.host.px(20); y: panel.host.px(20); text: panel.editor.tr("Add widgets"); Accessible.role: Accessible.Heading }
    Pill {
        id: done
        objectName: "done"
        host: panel.host
        x: panel.width - 20 - width; y: panel.host.px(12)
        width: 72
        text: panel.editor.tr("Done")
        onActivated: panel.editor.finish()
    }

    Rectangle {
        x: panel.host.px(20); y: panel.host.px(60)
        width: panel.width - 40; height: 36; radius: 10
        color: panel.t.tile
        border.width: search.activeFocus ? panel.host.px(2) : 0
        border.color: panel.t.focus
        Icon { host: panel.host; name: "magnifying-glass"; tint: panel.t.lo; x: panel.host.px(12); y: panel.host.px(10) }
        TextInput {
            id: search
            objectName: "search"
            x: panel.host.px(36); width: parent.width - 48; height: parent.height
            verticalAlignment: TextInput.AlignVCenter
            clip: true
            color: panel.t.hi
            selectionColor: panel.t.focus
            selectedTextColor: panel.t.onacc
            font.family: "Inter"; font.pixelSize: 13; font.weight: Font.Medium
            renderType: Text.NativeRendering
            Accessible.role: Accessible.EditableText
            Accessible.name: panel.editor.tr("Search widgets")
            Keys.onDownPressed: list.forceActiveFocus()
            Keys.onReturnPressed: panel.add()
            Keys.onEnterPressed: panel.add()
            Label { host: panel.host; kind: "body"; visible: search.text === ""; color: panel.t.lo; height: parent.height; text: panel.editor.tr("Search widgets") }
        }
    }

    ListView {
        id: list
        objectName: "list"
        x: panel.host.px(20); y: panel.host.px(112)
        width: panel.width - 40; height: panel.listHeight
        clip: contentHeight > height
        boundsBehavior: Flickable.StopAtBounds
        interactive: contentHeight > height
        model: panel.found
        Accessible.role: Accessible.List
        Accessible.name: panel.editor.tr("Widgets")
        Keys.onUpPressed: if (panel.row > 0) panel.pick(panel.row - 1, panel.size); else search.forceActiveFocus()
        Keys.onDownPressed: panel.pick(panel.row + 1, panel.size)
        Keys.onLeftPressed: shiftSize(-1)
        Keys.onRightPressed: shiftSize(1)
        Keys.onReturnPressed: panel.add()
        Keys.onEnterPressed: panel.add()
        Keys.onSpacePressed: panel.add()
        function shiftSize(by) {
            if (!panel.entry)
                return
            var next = panel.entry.sizes[panel.entry.sizes.indexOf(panel.size) + by]
            if (next)
                panel.size = next
        }

        delegate: Item {
            id: line
            required property var modelData
            required property int index
            readonly property bool current: index === panel.row
            width: list.width - (list.interactive ? 8 : 0); height: panel.rowPitch
            Accessible.role: Accessible.ListItem
            Accessible.name: panel.editor.tr(modelData.name)
            Accessible.selected: current

            Rectangle {
                width: parent.width; height: line.height - 2; radius: 10
                color: line.current ? panel.t.sel : rowArea.containsMouse ? panel.t.tile : panel.t.sf
                border.width: line.current && list.activeFocus ? panel.host.px(2) : 0
                border.color: panel.t.focus
            }
            MouseArea {
                id: rowArea
                width: parent.width; height: line.height - 2
                hoverEnabled: true
                onClicked: { list.forceActiveFocus(); panel.pick(line.index, panel.size) }
                onDoubleClicked: panel.add()
            }
            Label { host: panel.host; kind: "body"; x: panel.host.px(12); y: Math.floor((line.height - 18) / 2); width: 148; elide: Text.ElideRight; text: panel.editor.tr(line.modelData.name) }
            Repeater {
                // Fixed places, so each size stands in the same column on every row.
                model: [["S", 168, 48], ["M", 220, 60], ["L", 284, 48]]
                Rectangle {
                    id: chip
                    required property var modelData
                    readonly property bool chosen: line.current && panel.size === modelData[0]
                    objectName: "chip-" + line.modelData.view + "-" + modelData[0]
                    visible: line.modelData.sizes.indexOf(modelData[0]) >= 0
                    x: panel.host.px(modelData[1]); y: Math.floor((line.height - 26) / 2)
                    width: modelData[2]; height: 24; radius: 6
                    color: chosen ? panel.t.sf : chipArea.containsMouse ? panel.t.tileh : "transparent"
                    border.width: panel.host.px(1)
                    border.color: chosen ? panel.t.edgeh : line.current ? panel.t.edge : panel.t.sep
                    Label {
                        host: panel.host; kind: "caption"; color: panel.t.hi
                        width: parent.width; y: panel.host.px(4)
                        horizontalAlignment: Text.AlignHCenter
                        text: panel.sizeNames[chip.modelData[0]]
                    }
                    MouseArea {
                        id: chipArea
                        anchors.fill: parent
                        hoverEnabled: true
                        cursorShape: Qt.PointingHandCursor
                        onClicked: { list.forceActiveFocus(); panel.pick(line.index, chip.modelData[0]) }
                        onDoubleClicked: panel.add()
                    }
                }
            }
        }
        Label {
            host: panel.host; kind: "body"; color: panel.t.lo
            visible: panel.found.length === 0
            x: panel.host.px(12); y: panel.host.px(13)
            text: panel.editor.tr("No widget with that name")
        }
    }

    // Only while there is more to see than fits.
    Rectangle {
        objectName: "scrollMark"
        visible: list.interactive
        x: list.x + list.width - 3; width: 3; radius: 1
        y: list.y + Math.round(list.visibleArea.yPosition * list.height)
        height: Math.round(list.visibleArea.heightRatio * list.height)
        color: panel.t.edgeh
    }
    Label {
        host: panel.host; kind: "caption"
        visible: panel.entry !== null
        x: panel.host.px(20); y: 112 + panel.listHeight + 8
        width: panel.width - 40; elide: Text.ElideRight
        text: panel.entry ? [panel.entry.live ? panel.editor.tr("Preview") : panel.editor.tr("Preview with example values"),
                             panel.editor.tr(panel.entry.name), panel.sizeNames[panel.size]].join(" · ") : ""
    }
    WidgetPreview {
        id: shown
        objectName: "preview"
        visible: panel.entry !== null && !panel.editor.adding
        entry: panel.entry
        size: panel.size
        dark: panel.editor.dark
        tr: panel.editor.tr
        // A small card stands in the middle, the others fill the width.
        x: panel.host.px((panel.width - width) / 2); y: 112 + panel.listHeight + 32
        width: implicitWidth; height: implicitHeight
        Accessible.ignored: true
    }
    // The place the preview left while it is dragged out.
    Rectangle {
        visible: panel.editor.adding !== null
        x: shown.x; y: shown.y; width: shown.width; height: shown.height; radius: 20
        color: "transparent"
        border.width: panel.host.px(1)
        border.color: panel.t.edge
    }
    // Over the preview: it is a picture to drag, its own buttons do nothing here.
    MouseArea {
        objectName: "previewArea"
        x: shown.x; y: shown.y; width: shown.width; height: shown.height
        enabled: panel.entry !== null
        hoverEnabled: true
        cursorShape: panel.editor.adding ? Qt.ClosedHandCursor : Qt.OpenHandCursor
        property point from
        onPressed: (m) => { panel.editor.halted = false; list.forceActiveFocus(); from = Qt.point(m.x, m.y) }
        onPositionChanged: (m) => {
            if (!pressed || panel.editor.halted)
                return
            var p = mapToItem(panel.editor, m.x, m.y)
            if (!panel.editor.adding && Math.abs(m.x - from.x) + Math.abs(m.y - from.y) >= Application.styleHints.startDragDistance)
                panel.editor.startAdding(panel.entry, panel.size)
            if (panel.editor.adding)
                panel.editor.carry(p.x - from.x, p.y - from.y, p.x, p.y)
        }
        onReleased: if (panel.editor.adding) panel.editor.drop()
        onCanceled: if (panel.editor.adding) panel.editor.putBack()
    }
    Label {
        id: hint
        host: panel.host; kind: "caption"
        x: panel.host.px(20); y: 112 + panel.listHeight + 32 + (panel.entry ? shown.implicitHeight : 0) + 12
        width: panel.width - 40
        height: Math.max(16, implicitHeight)
        wrapMode: Text.WordWrap
        text: panel.editor.notice !== "" ? panel.editor.notice : panel.editor.tr("Drag the preview onto the desktop, or press Enter to add it.")
        color: panel.editor.notice !== "" ? panel.t.hi : panel.t.lo
    }
}
