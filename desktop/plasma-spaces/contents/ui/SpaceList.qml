/*
    The list that opens from the Spaces widget: one row per space, then New
    space and Edit spaces, then a hint. Pure QtQuick, no Plasma imports; the
    host passes the icon component and the colours.

    SPDX-License-Identifier: GPL-3.0-or-later
*/

pragma ComponentBehavior: Bound

import QtQuick
import "spaces.js" as S

Item {
    id: list

    property var spaces: []               // [{id, name, icon}]
    property string currentId: ""
    property color textColor: "#1f2328"
    property color dimColor: "#6b7280"
    property color accentColor: "#4db491"
    property color hoverColor: "#14000000"
    property color separatorColor: "#14000000"
    property font textFont: Qt.application.font
    property Component iconComponent: null
    property string hint: qsTr("Meta+Tab switches to the next space")
    property bool showHint: true
    signal chosen(string id)
    signal newSpace()
    signal editSpaces()
    signal closeRequested()

    readonly property int rowCount: spaces.length + 2   // spaces, New space, Edit spaces

    function rowAt(i) {
        if (i < spaces.length) return spaceRepeater.itemAt(i)
        return i === spaces.length ? newRow : editRow
    }

    function focusCurrent() {
        var i = S.indexOfId(spaces, currentId)
        var r = rowAt(i >= 0 ? i : 0)
        if (r) r.forceActiveFocus()
    }

    implicitWidth: 264
    implicitHeight: column.implicitHeight + 16
    width: implicitWidth
    height: implicitHeight

    Accessible.role: Accessible.PopupMenu
    Accessible.name: qsTr("Spaces")

    component ListRow: Item {
        id: lr
        property int rowIndex: 0
        property string label: ""
        property string iconName: ""
        property bool isCurrent: false
        property bool spaceRow: false
        signal activated()
        width: parent ? parent.width : 264
        height: 40
        activeFocusOnTab: true
        Accessible.role: Accessible.MenuItem
        Accessible.name: label

        Rectangle {
            anchors.fill: parent
            anchors.leftMargin: 4
            anchors.rightMargin: 4
            radius: 8
            color: rowArea.containsMouse ? list.hoverColor : "transparent"
        }
        Rectangle {
            anchors.fill: parent
            anchors.leftMargin: 4
            anchors.rightMargin: 4
            radius: 8
            color: "transparent"
            border.width: 2
            border.color: list.accentColor
            visible: lr.activeFocus
        }
        Loader {
            id: rowIcon
            x: 16
            anchors.verticalCenter: parent.verticalCenter
            width: 18
            height: 18
            sourceComponent: list.iconComponent
        }
        Binding { target: rowIcon.item; property: "iconName"; value: lr.iconName; when: rowIcon.item !== null }
        Binding { target: rowIcon.item; property: "iconSize"; value: 18; when: rowIcon.item !== null }
        Binding { target: rowIcon.item; property: "iconColor"; value: list.textColor; when: rowIcon.item !== null }
        Text {
            objectName: "rowText"
            x: 16 + 18 + 12
            anchors.verticalCenter: parent.verticalCenter
            width: parent.width - x - 16 - 18 - 8
            elide: Text.ElideRight
            text: lr.spaceRow ? (lr.displayName !== "" ? lr.displayName : qsTr("Unnamed space")) : lr.plainLabel
            color: list.textColor
            font: list.textFont
        }
        Loader {
            id: checkIcon
            objectName: "check"
            anchors.right: parent.right
            anchors.rightMargin: 16
            anchors.verticalCenter: parent.verticalCenter
            width: 18
            height: 18
            visible: lr.isCurrent
            sourceComponent: list.iconComponent
        }
        Binding { target: checkIcon.item; property: "iconName"; value: "nizho-check-symbolic"; when: checkIcon.item !== null }
        Binding { target: checkIcon.item; property: "iconSize"; value: 18; when: checkIcon.item !== null }
        Binding { target: checkIcon.item; property: "iconColor"; value: list.accentColor; when: checkIcon.item !== null }

        property string displayName: ""
        property string plainLabel: ""

        MouseArea {
            id: rowArea
            anchors.fill: parent
            hoverEnabled: true
            cursorShape: Qt.PointingHandCursor
            onClicked: lr.activated()
        }
        Keys.onPressed: function (event) {
            if (event.key === Qt.Key_Return || event.key === Qt.Key_Enter || event.key === Qt.Key_Space) {
                lr.activated()
            } else if (event.key === Qt.Key_Escape) {
                list.closeRequested()
            } else if (event.key === Qt.Key_Up || event.key === Qt.Key_Down
                       || event.key === Qt.Key_Home || event.key === Qt.Key_End) {
                var n = S.moveFocus(lr.rowIndex, list.rowCount, event.key)
                if (n >= 0) list.rowAt(n).forceActiveFocus()
            } else {
                return
            }
            event.accepted = true
        }
    }

    Column {
        id: column
        x: 0
        y: 8
        width: list.width

        Repeater {
            id: spaceRepeater
            model: list.spaces
            ListRow {
                required property var modelData
                required property int index
                objectName: "spaceRow" + index
                rowIndex: index
                spaceRow: true
                displayName: modelData.name
                iconName: modelData.icon
                isCurrent: modelData.id === list.currentId
                label: (isCurrent ? qsTr("Space %1, current") : qsTr("Space %1")).arg(modelData.name !== "" ? modelData.name : qsTr("Unnamed space"))
                onActivated: list.chosen(modelData.id)
            }
        }

        Item {
            width: parent.width
            height: 8
            Rectangle { x: 12; y: 4; width: parent.width - 24; height: 1; color: list.separatorColor }
        }

        ListRow {
            id: newRow
            objectName: "newSpaceRow"
            rowIndex: list.spaces.length
            iconName: "nizho-plus-symbolic"
            plainLabel: qsTr("New space\u2026")
            label: qsTr("New space")
            onActivated: list.newSpace()
        }
        ListRow {
            id: editRow
            objectName: "editSpacesRow"
            rowIndex: list.spaces.length + 1
            iconName: "nizho-pencil-simple-symbolic"
            plainLabel: qsTr("Edit spaces\u2026")
            label: qsTr("Edit spaces")
            onActivated: list.editSpaces()
        }

        Item {
            width: parent.width
            height: 8
            visible: list.showHint
            Rectangle { x: 12; y: 4; width: parent.width - 24; height: 1; color: list.separatorColor }
        }
        Text {
            objectName: "hint"
            visible: list.showHint
            x: 16
            width: parent.width - 32
            height: visible ? 32 : 0
            verticalAlignment: Text.AlignVCenter
            elide: Text.ElideRight
            text: list.hint
            color: list.dimColor
            font.family: list.textFont.family
            font.pixelSize: Math.max(10, Math.round((list.textFont.pixelSize > 0 ? list.textFont.pixelSize : 13) * 0.85))
            Accessible.role: Accessible.StaticText
            Accessible.name: text
        }
    }
}
