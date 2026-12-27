// A page of the menu: Back and the page's name, a list that scrolls when it is taller than the room there
// is, and (where there is one) a line at the bottom that opens the page in Settings. A page can also have rows above and below
// its list that stay in place while the list scrolls.
//
// SPDX-License-Identifier: GPL-3.0-or-later

import QtQuick
import "../parts"

Item {
    id: page
    required property Theme t
    property string title
    property string under                   // one quiet sentence under the name
    property string settingsLabel           // "" for a page without that line
    property string address                 // the page in Settings (backend/Commands.qml knows what opens it)
    property string backLabel: i18n("Back")
    property real maxHeight: 10000
    property string footIcon: "sliders-horizontal"
    property bool footOut: false            // an arrow that says: this leaves the menu
    property int rowHeight: 0               // of a list of equal rows: a cut list then ends after a whole one
    default property alias content: column.data
    property alias above: aboveColumn.data
    property alias below: belowColumn.data
    readonly property real aboveHeight: Math.ceil(aboveColumn.height)
    readonly property real listHeight: Math.ceil(column.height)
    property alias tail: header.tail
    readonly property Item backButton: header.backButton
    readonly property Item footerButton: footer

    signal back()
    signal requested(string what)

    implicitWidth: 440
    readonly property int headHeight: under === "" ? 56 : 62 + Math.ceil(sentence.height)
    readonly property int footHeight: settingsLabel === "" ? 0 : 49
    readonly property int frame: headHeight + footHeight
    // The rows below stay whole as long as 120 px of the list still show; on a shorter screen they scroll too.
    readonly property real belowHeight: Math.max(0, Math.min(Math.ceil(belowColumn.height), maxHeight - frame - aboveHeight - Math.min(listHeight, 120)))
    readonly property real room: Math.max(0, maxHeight - frame - aboveHeight - belowHeight)
    readonly property real shownHeight: listHeight <= room ? listHeight
        : rowHeight > 0 && room > rowHeight + 8 ? Math.floor((room - 8) / rowHeight) * rowHeight + 8 : room
    implicitHeight: frame + aboveHeight + shownHeight + belowHeight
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
    Column { id: aboveColumn; x: 16; y: page.headHeight; width: 408 }
    Label { id: sentence; visible: page.under !== ""; x: 50; y: 50; width: 374; text: page.under; px: 12; wrapMode: Text.Wrap; color: page.t.lo }
    Flickable {
        id: list
        objectName: "list"
        y: page.headHeight + page.aboveHeight
        width: page.width
        height: page.height - page.frame - page.aboveHeight - page.belowHeight
        contentHeight: column.height
        boundsBehavior: Flickable.StopAtBounds
        interactive: contentHeight > height
        clip: interactive
        onContentHeightChanged: returnToBounds()
        Column { id: column; x: 16; width: 408 }
    }
    Flickable {
        id: lower
        y: page.height - page.footHeight - page.belowHeight
        width: page.width
        height: page.belowHeight
        contentHeight: belowColumn.height
        boundsBehavior: Flickable.StopAtBounds
        interactive: contentHeight > height + 0.5
        clip: interactive
        onContentHeightChanged: returnToBounds()
        Column { id: belowColumn; x: 16; width: 408 }
    }
    component Thumb: Rectangle {
        required property Flickable of
        visible: of.contentHeight > of.height + 0.5
        x: page.width - 8
        y: of.y + Math.round(of.visibleArea.yPosition * of.height)
        width: 4
        height: Math.round(of.visibleArea.heightRatio * of.height)
        radius: 2
        color: page.t.switchOff
    }
    Thumb { of: list }
    Thumb { of: lower }
    function toTop() { list.contentY = 0 }
    // The control with the keyboard is always in view.
    Connections {
        target: page.Window.window
        ignoreUnknownSignals: true
        function onActiveFocusItemChanged() {
            var item = page.Window.window.activeFocusItem
            for (var up = item; up; up = up.parent) {
                if (up !== column && up !== belowColumn) continue
                var view = up === column ? list : lower, top = item.mapToItem(up, 0, 0).y
                if (top < view.contentY) view.contentY = top
                else if (top + item.height > view.contentY + view.height) view.contentY = top + item.height - view.height
                return
            }
        }
    }

    Line { visible: page.footHeight > 0; t: page.t; x: 16; y: page.height - 49; width: 408 }
    Press {
        id: footer
        objectName: "settingsLink"
        visible: page.footHeight > 0
        x: 16
        y: page.height - 48
        width: 408
        height: 47
        label: page.settingsLabel
        onClicked: page.requested("address:" + page.address)
        Rectangle { anchors.fill: parent; anchors.leftMargin: -8; anchors.rightMargin: -8; anchors.margins: 4; radius: 8; color: footer.hovered ? page.t.tile : "transparent" }
        Icon { x: 2; anchors.verticalCenter: parent.verticalCenter; name: page.footIcon; size: 20; color: page.t.hi }
        Label { x: 36; anchors.verticalCenter: parent.verticalCenter; text: page.settingsLabel; font.weight: Font.Medium; color: page.t.hi }
        Icon { visible: page.footOut; anchors { right: parent.right; verticalCenter: parent.verticalCenter } name: "arrow-square-out"; size: 16; color: page.t.lo }
        FocusRing { t: page.t; visible: footer.visualFocus }
    }
}
