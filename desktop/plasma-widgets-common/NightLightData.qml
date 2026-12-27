// Night light as KWin reports it. The first time it is turned on it gets fixed times, 8 pm to 6 am, which need no
// location. Hours, a place or "all day" that a person has set stay as they are: Plasma writes its own default, the
// sunset at your place, by leaving it out, so a switch that was used before counts as set too. The same rule as in
// Nizho Settings (night_writes in nizho-settings/src/main.rs); keep the two in step.
//
// plasma-api: org.kde.plasma.workspace.dbus Properties properties updateAll
// plasma-api: org.kde.plasma.workspace.dbus DBusServiceWatcher registered
// plasma-api-strings: org.kde.plasma.workspace.dbus watchedService
// plasma-api-lib: org.kde.plasma.workspace.dbus libKF6ConfigCore.so
//
// SPDX-License-Identifier: GPL-3.0-or-later

import QtQuick
import org.kde.plasma.workspace.dbus as DBus

Item {
    id: data

    readonly property alias state: night
    readonly property bool inhibited: known && String(props.properties.inhibited) === "true"
    readonly property bool known: watch.registered && props.properties.enabled !== undefined

    readonly property string onCommand: "if [ -z \"$(kreadconfig6 --file knighttimerc --group General --key Source)"
        + "$(kreadconfig6 --file knighttimerc --group Location --key Automatic)"
        + "$(kreadconfig6 --file kwinrc --group NightColor --key Active)\" ]; then"
        + " kwriteconfig6 --notify --file knighttimerc --group General --key Source Times"
        + " && kwriteconfig6 --notify --file knighttimerc --group Times --key SunsetStart 20:00:00"
        + " && kwriteconfig6 --notify --file knighttimerc --group Times --key SunriseStart 06:00:00; fi"
        + " && { [ -n \"$(kreadconfig6 --file kwinrc --group NightColor --key Mode)\" ]"
        + " || kwriteconfig6 --notify --file kwinrc --group NightColor --key Mode DarkLight; }"
        + " && kwriteconfig6 --notify --file kwinrc --group NightColor --key Active true"
    readonly property string offCommand: "kwriteconfig6 --notify --file kwinrc --group NightColor --key Active false"
    readonly property string applyCommand: "dbus-send --session --type=method_call --dest=org.kde.KWin /KWin org.kde.KWin.reconfigure"

    function toggle() {
        var target = !night.actual
        if (!night.request(target))
            return
        runner.run("read 10 sh -c '" + (target ? onCommand : offCommand) + " && " + applyCommand + "'",
            function (code) {
                if (code !== 0)
                    night.fail()
                props.updateAll()
            })
    }

    DBus.Properties {
        id: props
        busType: DBus.BusType.Session
        service: "org.kde.KWin"; path: "/org/kde/KWin/NightLight"; iface: "org.kde.KWin.NightLight"
    }
    DBus.DBusServiceWatcher {
        id: watch
        busType: DBus.BusType.Session
        watchedService: "org.kde.KWin"
        onRegisteredChanged: if (registered) props.updateAll()
    }
    Component.onCompleted: if (watch.registered) props.updateAll()
    RunCommand { id: runner }
    ToggleState {
        id: night
        available: data.known && String(props.properties.available) === "true"
        actual: data.known && String(props.properties.enabled) === "true"
    }
}
