// What edit mode draws over one widget: the remove button, the focus ring, the corner to drag, and the areas that
// take the pointer.
import QtQuick
import org.nizho.ribbon

Item {
    id: frame

    required property var editor
    // { item, plugin, sizes, name } from the desktop.
    required property var entry
    readonly property var host: editor.look
    readonly property bool selected: activeFocus || lifted
    readonly property bool lifted: editor.moving === frame
    readonly property bool canResize: entry.sizes.length > 1
    readonly property rect box: Qt.rect(x, y, width, height)

    // While it is dragged the widget follows the pointer, and so does this frame.
    x: entry.item.x; y: entry.item.y
    width: entry.item.width; height: entry.item.height

    onActiveFocusChanged: if (activeFocus) editor.chosen = entry.item
    Component.onCompleted: if (editor.chosen === entry.item) forceActiveFocus()

    Accessible.role: Accessible.Button
    Accessible.focusable: true
    Accessible.name: entry.name
    Accessible.description: editor.tr("Arrow keys move it, Shift and arrow keys resize it, Delete removes it.")

    Rectangle {
        objectName: "ring"
        visible: frame.selected
        anchors.fill: parent
        anchors.margins: -frame.host.px(4)
        radius: 24
        color: "transparent"
        border.width: frame.host.px(2)
        border.color: frame.host.t.focus
    }
    MouseArea {
        id: body
        anchors.fill: parent
        hoverEnabled: true
        acceptedButtons: Qt.LeftButton
        cursorShape: frame.lifted ? Qt.ClosedHandCursor : Qt.OpenHandCursor
        property point from
        onPressed: (m) => { frame.editor.halted = false; frame.forceActiveFocus(); from = Qt.point(m.x, m.y) }
        onPositionChanged: (m) => {
            if (!pressed || frame.editor.halted)
                return
            var p = mapToItem(frame.editor, m.x, m.y)
            if (!frame.lifted && Math.abs(m.x - from.x) + Math.abs(m.y - from.y) >= Application.styleHints.startDragDistance)
                frame.editor.lift(frame)
            if (frame.lifted)
                frame.editor.carry(p.x - from.x, p.y - from.y, p.x, p.y)
        }
        onReleased: if (frame.lifted) frame.editor.drop()
        onCanceled: if (frame.lifted) frame.editor.putBack()
    }
    RoundButton {
        objectName: "remove"
        visible: !frame.lifted
        host: frame.host
        icon: "x"
        hot: removeArea.containsMouse
        x: -frame.host.px(8); y: x
        Accessible.role: Accessible.Button
        Accessible.name: frame.editor.tr("Remove %1", frame.entry.name)
        Accessible.onPressAction: frame.editor.removeWidget(frame)
        MouseArea {
            id: removeArea
            anchors.fill: parent
            anchors.margins: -4
            hoverEnabled: true
            cursorShape: Qt.PointingHandCursor
            onClicked: frame.editor.removeWidget(frame)
        }
    }
    RoundButton {
        objectName: "corner"
        visible: frame.canResize && (frame.selected || body.containsMouse || corner.containsMouse || corner.pressed)
        host: frame.host
        icon: "arrows-out-simple"
        hot: corner.containsMouse
        x: frame.width - frame.host.px(14); y: frame.height - frame.host.px(14)
        MouseArea {
            id: corner
            anchors.fill: parent
            anchors.margins: -4
            hoverEnabled: true
            cursorShape: Qt.SizeFDiagCursor
            onPressed: { frame.editor.halted = false; frame.forceActiveFocus() }
            onPositionChanged: (m) => {
                if (!pressed || frame.editor.halted)
                    return
                var p = mapToItem(frame, m.x, m.y)
                frame.editor.stretch(frame, p.x, p.y)
            }
            onReleased: frame.editor.endStretch(true)
            onCanceled: frame.editor.endStretch(false)
        }
    }
}
