// A 60 px tile: a round icon, a name and what it is doing now. The left part switches; the arrow on the right
// opens more. `whole`: the tile is one button and the arrow is only a mark. `dim`: the hardware is missing.
//
// SPDX-License-Identifier: GPL-3.0-or-later

import QtQuick

Rectangle {
    id: tile
    required property Theme t
    property string icon
    property string title
    property string detail
    property bool on: false
    property bool dim: false
    property bool arrow: true
    property bool whole: false
    property bool checkable: true            // the left part is an on/off switch
    property string arrowLabel
    readonly property Item mainButton: main
    readonly property Item arrowButton: go

    signal toggled()
    signal opened()

    implicitWidth: 200
    implicitHeight: 60
    radius: 8
    color: t.tile

    Press {
        id: main
        enabled: !tile.dim
        width: parent.width - (tile.arrow && !tile.whole ? go.width : 0)
        height: parent.height
        label: tile.title + ": " + tile.detail
        Accessible.role: tile.checkable ? Accessible.CheckBox : Accessible.Button
        Accessible.checkable: tile.checkable
        Accessible.checked: tile.checkable && tile.on
        onClicked: tile.whole ? tile.opened() : tile.toggled()

        Rectangle {
            id: disc
            x: 10
            y: 14
            width: 32
            height: 32
            radius: 16
            color: tile.on ? tile.t.ok : tile.t.disc
            Icon {
                anchors.centerIn: parent
                name: tile.icon
                size: 18
                color: tile.on ? tile.t.okInk : tile.dim ? tile.t.off : tile.t.hi
            }
        }
        Column {
            x: 50
            anchors.verticalCenter: parent.verticalCenter
            width: parent.width - x - (tile.arrow && tile.whole ? go.width : 8)
            Label { width: parent.width; text: tile.title; font.weight: Font.Medium; color: tile.dim ? tile.t.off : tile.t.hi }
            Label { width: parent.width; text: tile.detail; px: 12; color: tile.dim ? tile.t.off : tile.t.lo }
        }
        FocusRing { t: tile.t; visible: main.visualFocus }
    }

    Press {
        id: go
        visible: tile.arrow
        // On a whole tile the arrow is a mark: a click on it opens too, and focus stays with the tile.
        enabled: !tile.dim
        focusPolicy: tile.whole ? Qt.NoFocus : Qt.StrongFocus
        anchors.right: parent.right
        width: 44
        height: parent.height
        label: tile.arrowLabel
        Accessible.ignored: tile.whole
        onClicked: tile.opened()

        Rectangle {
            visible: !tile.whole
            width: Math.max(1, Math.round(Screen.devicePixelRatio)) / Screen.devicePixelRatio
            height: parent.height
            color: tile.t.ui
        }
        Icon { anchors.centerIn: parent; name: "caret-right"; size: 16; color: tile.t.lo }
        FocusRing { t: tile.t; visible: go.visualFocus }
    }
}
