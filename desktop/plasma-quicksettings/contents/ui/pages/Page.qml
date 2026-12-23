// A page of the menu: Back and the page's name, a list that scrolls when it is taller than the room there
// is, and one line at the bottom that opens the page in Settings.
//
// SPDX-License-Identifier: GPL-3.0-or-later

import QtQuick
import "../parts"

Item {
    id: page
    required property Theme t
    property string title
    property string settingsLabel
    property string address                 // the page in Settings (backend/Commands.qml knows what opens it)
    property string backLabel: i18n("Back")
    property real maxHeight: 10000
    default property alias content: column.data
    property alias tail: header.tail
    readonly property Item backButton: header.backButton
    readonly property Item footerButton: footer

    signal back()
    signal requested(string what)

    implicitWidth: 440
    implicitHeight: Math.min(maxHeight, 56 + Math.ceil(column.height) + 49)
    width: implicitWidth
    height: implicitHeight

    PageHeader {
        id: header
        t: page.t
        x: 16
        width: 408
        title: page.title
        backLabel: page.backLabel
        onBackClicked: page.back()
    }
    Flickable {
        id: list
        y: 56
        width: page.width
        height: page.height - 105
        contentHeight: column.height
        boundsBehavior: Flickable.StopAtBounds
        interactive: contentHeight > height
        clip: true
        Column { id: column; x: 16; width: 408 }
    }
    Rectangle {
        visible: list.contentHeight > list.height + 0.5
        x: page.width - 8
        y: list.y + Math.round(list.visibleArea.yPosition * list.height)
        width: 4
        height: Math.round(list.visibleArea.heightRatio * list.height)
        radius: 2
        color: page.t.knobEdge
    }
    // The control with the keyboard is always in view.
    Connections {
        target: page.Window.window
        ignoreUnknownSignals: true
        function onActiveFocusItemChanged() {
            var item = page.Window.window.activeFocusItem
            for (var up = item; up; up = up.parent) {
                if (up !== column) continue
                var top = item.mapToItem(column, 0, 0).y
                if (top < list.contentY) list.contentY = top
                else if (top + item.height > list.contentY + list.height) list.contentY = top + item.height - list.height
                return
            }
        }
    }

    Line { t: page.t; x: 16; y: page.height - 49; width: 408 }
    Press {
        id: footer
        objectName: "settingsLink"
        x: 16
        y: page.height - 48
        width: 408
        height: 47
        label: page.settingsLabel
        onClicked: page.requested("address:" + page.address)
        Rectangle { anchors.fill: parent; anchors.leftMargin: -8; anchors.rightMargin: -8; anchors.margins: 4; radius: 8; color: footer.hovered ? page.t.tile : "transparent" }
        Icon { x: 2; anchors.verticalCenter: parent.verticalCenter; name: "sliders-horizontal"; size: 20; color: page.t.hi }
        Label { x: 36; anchors.verticalCenter: parent.verticalCenter; text: page.settingsLabel; font.weight: Font.Medium; color: page.t.hi }
        FocusRing { t: page.t; visible: footer.visualFocus }
    }
}
