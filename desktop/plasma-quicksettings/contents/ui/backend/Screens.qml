// Every screen's brightness, the keyboard light and Night Light, for the Display page. Loaded with the page.
//
// plasma-api: org.kde.plasma.private.brightnesscontrolplugin ScreenBrightnessControl displays setBrightness isSilent
// plasma-api: org.kde.plasma.private.brightnesscontrolplugin KeyboardBrightnessControl isBrightnessAvailable brightness brightnessMax isSilent
// plasma-api: org.kde.plasma.private.brightnesscontrolplugin NightLightInhibitor inhibited
// plasma-api-strings: org.kde.plasma.private.brightnesscontrolplugin displayName label isInternal brightness maxBrightness
// plasma-api: org.kde.plasma.workspace.dbus Properties properties updateAll
// plasma-api-lib: org.kde.plasma.workspace.dbus libKF6ConfigCore.so
//
// SPDX-License-Identifier: GPL-3.0-or-later

import QtQuick
import org.kde.plasma.private.brightnesscontrolplugin
import org.kde.plasma.workspace.dbus as DBus
import org.nizho.widgets as Widgets

QtObject {
    id: screens

    property QtObject control: ScreenBrightnessControl { isSilent: true }
    property QtObject keys: KeyboardBrightnessControl { isSilent: true }
    // The same switch as on the desktop widget and in Settings: on for good, the first time from 8 pm to 6 am.
    property QtObject nightLight: Widgets.NightLightData {}
    // KWin itself knows whether it is warming the screen right now.
    property QtObject night: DBus.Properties {
        busType: DBus.BusType.Session
        service: "org.kde.KWin.NightLight"; path: "/org/kde/KWin/NightLight"; iface: "org.kde.KWin.NightLight"
        Component.onCompleted: updateAll()
    }

    readonly property var displays: control.displays
    readonly property bool hasKeyLight: keys.isBrightnessAvailable && keys.brightnessMax > 0
    readonly property bool nightThere: nightLight.state.available
    readonly property bool nightOn: nightLight.state.on
    readonly property bool nightFailed: nightLight.state.failed
    readonly property bool nightWarming: String(night.properties.running) === "true"
    readonly property bool nightPaused: NightLightInhibitor.inhibited

    function id(model) { return model.displayName }
    function internal(model) { return model.isInternal }
    function name(model) { return model.isInternal ? "" : model.label }
    function percent(model) { return model.maxBrightness > 0 ? Math.round(model.brightness * 100 / model.maxBrightness) : -1 }
    function setPercent(model, value) {
        if (model.maxBrightness > 0) control.setBrightness(model.displayName, Math.round(value * model.maxBrightness / 100))
    }
    function setKeyLight(value) { keys.brightness = value }
    function switchNight() { nightLight.toggle() }
}
