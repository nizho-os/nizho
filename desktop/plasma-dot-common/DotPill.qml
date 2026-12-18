// A Dot Pill control. Click, Space or Enter toggles/fires it. Give it an Accessible.name.
import QtQuick
import org.kde.kirigami as Kirigami
import org.nizho.dot

Rectangle {
    id: control

    property string kind: "w"
    property bool checked: false
    // An ON toggle is black (kind "inv"); only mic off, focus running and recording use "acc".
    property string checkedKind: "inv"
    property alias text: label.text
    default property alias content: row.data
    required property string accessibleName
    signal clicked()

    readonly property bool dark: Kirigami.ColorUtils.brightnessForColor(Kirigami.Theme.backgroundColor) === Kirigami.ColorUtils.Dark
    readonly property color bg: Dot.colours(checked ? checkedKind : kind, dark).bg
    readonly property color fg: Dot.colours(checked ? checkedKind : kind, dark).fg

    implicitWidth: Math.max(Dot.pillHeight * 2, label.implicitWidth + Dot.padding * 2)
    implicitHeight: Dot.pillHeight
    radius: height / 2
    color: bg
    activeFocusOnTab: true

    Accessible.role: Accessible.Button
    Accessible.name: accessibleName
    Accessible.checkable: true
    Accessible.checked: checked
    Accessible.onPressAction: control.clicked()

    Row {
        id: row
        anchors.centerIn: parent
        spacing: 6
        Text {
            id: label
            visible: text.length > 0
            color: control.fg
            font.family: Dot.textFont
            font.pixelSize: 13
        }
    }

    Rectangle {
        anchors.fill: parent
        anchors.margins: -3
        radius: control.radius + 3
        color: "transparent"
        border.width: 2
        border.color: control.fg
        visible: control.activeFocus
    }

    MouseArea {
        anchors.fill: parent
        cursorShape: Qt.PointingHandCursor
        onClicked: { control.forceActiveFocus(); control.clicked() }
    }

    Keys.onSpacePressed: control.clicked()
    Keys.onReturnPressed: control.clicked()
    Keys.onEnterPressed: control.clicked()
}
