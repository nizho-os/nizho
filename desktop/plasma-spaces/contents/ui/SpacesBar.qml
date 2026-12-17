/*
    The Spaces widget as it sits in the top bar: the ridge, and with more than
    one space, the current space's icon and name with a caret that opens the
    list. With only desktops it is the ridge alone. Pure QtQuick, no Plasma
    imports; the host passes the icon component and the colours.

    SPDX-License-Identifier: GPL-3.0-or-later
*/

import QtQuick

Item {
    id: bar

    property string mode: "desktops"      // "spaces" or "desktops"
    property var spaces: []               // [{id, name, icon}]
    property string currentId: ""
    property int desktopCount: 1
    property int currentDesktop: 0        // zero-based
    property color lineColor: "#8b919b"
    property color markColor: "#4db491"
    property color textColor: "#1f2328"
    property font textFont: Qt.application.font
    property Component iconComponent: null
    signal spaceActivated(string id)
    signal desktopActivated(int index)
    signal listToggled()

    readonly property int currentIndex: {
        for (var i = 0; i < spaces.length; i++) {
            if (spaces[i].id === currentId) return i
        }
        return -1
    }
    readonly property var currentSpace: currentIndex >= 0 ? spaces[currentIndex] : null
    readonly property string currentName: currentSpace && currentSpace.name !== "" ? currentSpace.name : qsTr("Unnamed space")
    readonly property string shownName: currentName.length > 12 ? currentName.slice(0, 12).trim() + "\u2026" : currentName

    function labelsFor() {
        var out = []
        for (var i = 0; i < spaces.length; i++) {
            var n = spaces[i].name !== "" ? spaces[i].name : qsTr("Unnamed space")
            out.push((i === currentIndex ? qsTr("Space %1, current") : qsTr("Space %1")).arg(n))
        }
        return out
    }

    implicitWidth: row.implicitWidth
    implicitHeight: 28

    Row {
        id: row
        height: bar.height
        spacing: 8

        Ridge {
            id: ridge
            objectName: "ridge"
            anchors.verticalCenter: parent.verticalCenter
            height: 22
            count: bar.mode === "spaces" ? bar.spaces.length : bar.desktopCount
            current: bar.mode === "spaces" ? bar.currentIndex : bar.currentDesktop
            labels: bar.mode === "spaces" ? bar.labelsFor() : []
            lineColor: bar.lineColor
            markColor: bar.markColor
            onActivated: function (index) {
                if (bar.mode === "spaces") bar.spaceActivated(bar.spaces[index].id)
                else bar.desktopActivated(index)
            }
        }

        // Icon, name and caret are one button.
        Item {
            id: button
            objectName: "spaceButton"
            visible: bar.mode === "spaces"
            anchors.verticalCenter: parent.verticalCenter
            width: visible ? content.implicitWidth + 16 : 0
            height: 28
            activeFocusOnTab: true
            Accessible.role: Accessible.Button
            Accessible.name: qsTr("Space %1, current. Show spaces").arg(bar.currentName)
            Keys.onPressed: function (event) {
                if (event.key === Qt.Key_Return || event.key === Qt.Key_Enter
                        || event.key === Qt.Key_Space || event.key === Qt.Key_Down) {
                    bar.listToggled()
                    event.accepted = true
                }
            }

            Rectangle {
                anchors.fill: parent
                radius: 6
                color: area.pressed ? Qt.alpha(bar.textColor, 0.14)
                                    : area.containsMouse ? Qt.alpha(bar.textColor, 0.08) : "transparent"
            }
            Rectangle {
                anchors.fill: parent
                radius: 6
                color: "transparent"
                border.width: 2
                border.color: bar.markColor
                visible: button.activeFocus
            }

            Row {
                id: content
                anchors.centerIn: parent
                spacing: 6
                Loader {
                    id: iconLoader
                    anchors.verticalCenter: parent.verticalCenter
                    sourceComponent: bar.iconComponent
                    width: 16
                    height: 16
                }
                Binding { target: iconLoader.item; property: "iconName"; value: bar.currentSpace ? bar.currentSpace.icon : ""; when: iconLoader.item !== null }
                Binding { target: iconLoader.item; property: "iconSize"; value: 16; when: iconLoader.item !== null }
                Binding { target: iconLoader.item; property: "iconColor"; value: bar.textColor; when: iconLoader.item !== null }
                Text {
                    objectName: "spaceName"
                    anchors.verticalCenter: parent.verticalCenter
                    text: bar.shownName
                    color: bar.textColor
                    font: bar.textFont
                }
                Loader {
                    id: caretLoader
                    anchors.verticalCenter: parent.verticalCenter
                    sourceComponent: bar.iconComponent
                    width: 12
                    height: 12
                }
                Binding { target: caretLoader.item; property: "iconName"; value: "nizho-caret-down-symbolic"; when: caretLoader.item !== null }
                Binding { target: caretLoader.item; property: "iconSize"; value: 12; when: caretLoader.item !== null }
                Binding { target: caretLoader.item; property: "iconColor"; value: bar.textColor; when: caretLoader.item !== null }
            }

            MouseArea {
                id: area
                anchors.fill: parent
                hoverEnabled: true
                cursorShape: Qt.PointingHandCursor
                onClicked: bar.listToggled()
            }
        }
    }
}
