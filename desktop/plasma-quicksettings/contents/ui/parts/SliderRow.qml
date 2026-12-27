// A 60 px row: an icon (or a mute button), the device's name, its value, the slider and an arrow.
// `percent` is -1 when there is nothing to set; `note` then says why.
//
// SPDX-License-Identifier: GPL-3.0-or-later

import QtQuick
import QtQuick.Templates as T
import org.kde.kirigami as Kirigami
import "../MenuText.js" as M

Item {
    id: row
    required property Theme t
    property string icon
    property string title
    property int percent: -1
    property string note
    property bool muteButton: false
    property bool muted: false
    property string muteLabel
    property string arrowLabel
    property bool arrow: true              // false on a page: the slider runs to the end
    property int textLeft: 50              // 36 on a page
    property int maximum: 100
    property int step: 5
    property string valueText               // in place of "NN%" when set
    property var appIcon                    // an app's own icon, in place of `icon`
    readonly property Item sliderItem: slider
    readonly property Item muteItem: mute
    readonly property Item arrowButton: go

    signal moved(int value)
    signal muteClicked()
    signal opened()

    implicitWidth: 408
    implicitHeight: 60

    Press {
        id: mute
        visible: row.muteButton
        enabled: row.percent >= 0
        y: 14
        width: 32
        height: 32
        label: row.muteLabel
        Accessible.checkable: true
        Accessible.checked: row.muted
        onClicked: row.muteClicked()
        Rectangle { anchors.fill: parent; radius: 16; color: row.t.btn }
        Icon { anchors.centerIn: parent; name: row.icon; size: 18; color: row.t.hi }
        FocusRing { t: row.t; radius: 16; visible: mute.visualFocus }
    }
    Icon { visible: !row.muteButton && row.appIcon === undefined; x: row.textLeft === 50 ? 6 : 2; y: 20; name: row.icon; size: 20; color: row.t.hi }
    Kirigami.Icon { visible: row.appIcon !== undefined; y: 18; width: 24; height: 24; source: row.appIcon === undefined ? "" : row.appIcon || "audio-x-generic"; fallback: "audio-x-generic" }

    Item {
        id: body
        x: row.textLeft
        width: row.width - row.textLeft - (row.arrow ? 48 : 0)
        height: row.height

        Label {
            y: 10
            width: parent.width - amount.width - 12
            text: M.plain(row.title)
            clip: true
            font.weight: Font.Medium
            color: row.t.hi
        }
        Label {
            id: amount
            y: 10
            height: 16
            anchors.right: parent.right
            px: 12
            font.features: ({ "tnum": 1 })
            text: row.percent < 0 ? row.note : row.valueText !== "" ? row.valueText : row.percent + "%"
            color: row.t.lo
        }
        T.Slider {
            id: slider
            y: 34
            width: parent.width
            height: 16
            enabled: row.percent >= 0
            from: 0
            to: row.maximum
            stepSize: row.step
            live: true
            focusPolicy: Qt.StrongFocus
            Accessible.name: M.plain(row.title)
            onMoved: row.moved(Math.round(slider.value))
            // Kept in step with the system, except while the pointer is holding the knob.
            Binding on value {
                when: !slider.pressed
                value: Math.min(row.maximum, Math.max(0, row.percent))
                restoreMode: Binding.RestoreNone
            }

            background: Item {
                Rectangle {
                    y: 6
                    width: parent.width
                    height: 4
                    radius: 2
                    color: row.t.track
                }
                Rectangle {
                    y: 6
                    width: Math.round(parent.width * slider.position)
                    height: 4
                    radius: 2
                    visible: slider.enabled
                    color: row.muted ? row.t.knobEdge : row.t.ok
                }
            }
            handle: Rectangle {
                x: Math.round(slider.position * (slider.width - width))
                width: 16
                height: 16
                radius: 8
                visible: slider.enabled
                color: row.t.knob
                border.width: 1
                border.color: row.t.knobEdge
                Rectangle {
                    visible: slider.visualFocus
                    anchors.centerIn: parent
                    width: 22
                    height: 22
                    radius: 11
                    color: "transparent"
                    border.width: 2
                    border.color: row.t.ok
                }
            }
        }
    }

    Press {
        id: go
        visible: row.arrow
        anchors.right: parent.right
        width: 44
        height: parent.height
        label: row.arrowLabel
        onClicked: row.opened()
        Icon { anchors.centerIn: parent; name: "caret-right"; size: 16; color: row.t.lo }
        FocusRing { t: row.t; visible: go.visualFocus }
    }
}
