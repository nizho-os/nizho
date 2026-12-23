// Screen brightness, through KDE's own module. The built-in screen comes first, else the first one listed.
//
// plasma-api: org.kde.plasma.private.brightnesscontrolplugin ScreenBrightnessControl displays isSilent setBrightness
// plasma-api-strings: org.kde.plasma.private.brightnesscontrolplugin displayName label isInternal brightness maxBrightness
//
// SPDX-License-Identifier: GPL-3.0-or-later

import QtQuick
import QtQml.Models
import org.kde.plasma.private.brightnesscontrolplugin

QtObject {
    id: screen

    property string id_                // the screen the slider sets
    property string name               // its own name; empty for the built-in one
    property bool internal: false
    property int current: 0
    property int maximum: 0
    readonly property int percent: maximum > 0 ? Math.round(current * 100 / maximum) : -1

    function setPercent(value) {
        if (maximum > 0) control.setBrightness(id_, Math.round(value * maximum / 100))
    }

    function choose() {
        var best = null
        for (var i = 0; i < list.count; i++) {
            var row = list.objectAt(i)
            if (row && (!best || (row.isInternal && !best.isInternal))) best = row
        }
        id_ = best ? best.displayName : ""
        internal = best ? best.isInternal : false
        name = best && !best.isInternal ? best.label : ""
        current = best ? best.brightness : 0
        maximum = best ? best.maxBrightness : 0
    }

    // Silent: the menu shows the value itself, so no on-screen bubble is wanted.
    property QtObject control: ScreenBrightnessControl { isSilent: true }
    property Instantiator list: Instantiator {
        model: screen.control.displays
        delegate: QtObject {
            required property string displayName
            required property string label
            required property bool isInternal
            required property int brightness
            required property int maxBrightness
            onBrightnessChanged: screen.choose()
            onMaxBrightnessChanged: screen.choose()
        }
        onObjectAdded: screen.choose()
        onObjectRemoved: screen.choose()
    }
}
