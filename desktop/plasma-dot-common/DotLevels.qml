// Three dot columns, 3, 5 and 7 dots high (the wall's power levels), the active one lit. Each column is one
// choice: focusable with Tab, picked by click, Space or Enter, and named for a screen reader. `columns` is a
// list of {id, rows, name} in drawing order; `active` is the id that is lit. Columns are 3 dots wide with one
// blank dot column between them, drawn through DotCells at pitch 12, diameter 8 (as DotBar).
import QtQuick

Item {
    id: lv

    property var columns: []
    property string active
    property bool enabled: true
    property color fg: "#0A0A0A"
    property color dim: "#210A0A0A"

    signal picked(string id)

    readonly property int pitch: 12
    readonly property int dotDiameter: 8
    readonly property int maxRows: 7
    // The scale of the window: Screen.devicePixelRatio is a whole number on Wayland (2 on a screen at 125 %).
    readonly property real dpr: Window.window ? Window.window.devicePixelRatio : 1
    readonly property int pitchDevice: Math.max(1, Math.round(pitch * dpr))
    readonly property int diameterDevice: Math.max(1, Math.min(pitchDevice, Math.round(dotDiameter * dpr)))
    readonly property real ringWidth: Dot.snap(2, dpr)
    // One column is three dots wide; the next starts four dot pitches on.
    readonly property real columnWidth: (2 * pitchDevice + diameterDevice) / dpr

    implicitWidth: columns.length > 0 ? ((columns.length - 1) * 4 + 2) * pitchDevice / dpr + diameterDevice / dpr : 0
    implicitHeight: ((maxRows - 1) * pitchDevice + diameterDevice) / dpr

    Repeater {
        id: rep
        model: lv.columns
        Item {
            id: col
            required property var modelData
            required property int index
            readonly property bool lit: lv.enabled && modelData.id === lv.active

            x: index * 4 * lv.pitchDevice / lv.dpr
            width: lv.columnWidth
            height: lv.implicitHeight
            activeFocusOnTab: lv.enabled

            Accessible.role: Accessible.RadioButton
            Accessible.name: modelData.name
            Accessible.checked: lit
            Accessible.focusable: lv.enabled
            Accessible.onPressAction: pick()

            function pick() {
                if (lv.enabled)
                    lv.picked(modelData.id)
            }

            // Arrow keys move focus along the group and wrap, as a radio group does; picking is Space or Enter.
            function move(step) {
                var n = rep.count
                if (n > 1)
                    rep.itemAt((index + step + n) % n).forceActiveFocus()
            }
            Keys.onLeftPressed: move(-1)
            Keys.onUpPressed: move(-1)
            Keys.onRightPressed: move(1)
            Keys.onDownPressed: move(1)
            Keys.onSpacePressed: pick()
            Keys.onReturnPressed: pick()
            Keys.onEnterPressed: pick()

            Rectangle {
                visible: col.activeFocus && lv.enabled
                x: -lv.ringWidth * 2; y: -lv.ringWidth * 2
                width: parent.width + lv.ringWidth * 4; height: parent.height + lv.ringWidth * 4
                color: "transparent"
                border.width: lv.ringWidth
                border.color: lv.fg
                antialiasing: false
            }

            DotCells {
                colors: ({ fg: lv.fg, dim: lv.dim })
                dots: {
                    var out = [], d = lv.diameterDevice / lv.dpr, p = lv.pitchDevice / lv.dpr
                    var top = lv.maxRows - col.modelData.rows
                    for (var r = 0; r < col.modelData.rows; r++)
                        for (var c = 0; c < 3; c++)
                            out.push({ x: c * p + d / 2, y: (top + r) * p + d / 2, d: d, c: col.lit ? "fg" : "dim" })
                    return out
                }
            }

            MouseArea {
                anchors.fill: parent
                enabled: lv.enabled
                cursorShape: Qt.PointingHandCursor
                onClicked: { col.forceActiveFocus(); col.pick() }
            }
        }
    }
}
