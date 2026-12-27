// The computer's battery and the batteries of other devices, from the model Plasma's battery applet uses.
//
// plasma-api: org.kde.plasma.private.battery BatteryControlModel hasInternalBatteries percent state pluggedIn smoothedRemainingMsec chargeStopThreshold Charging Discharging FullyCharged
// plasma-api-roles: org.kde.plasma.private.battery BatteryControlModel PrettyName Percent IsPowerSupply
//
// SPDX-License-Identifier: GPL-3.0-or-later

import QtQuick
import org.kde.plasma.private.battery
import "BatteryMath.js" as BatteryMath

Item {
    id: data

    readonly property bool hasInternalBatteries: battery.hasInternalBatteries
    readonly property int percent: battery.percent
    readonly property bool pluggedIn: battery.pluggedIn
    readonly property real smoothedRemainingMsec: battery.smoothedRemainingMsec
    readonly property int chargeStopThreshold: battery.chargeStopThreshold
    // "charging", "discharging", "full" or "idle" (Plasma's NoCharge).
    readonly property string stateName: {
        switch (battery.state) {
        case BatteryControlModel.Charging: return "charging"
        case BatteryControlModel.Discharging: return "discharging"
        case BatteryControlModel.FullyCharged: return "full"
        default: return "idle"
        }
    }
    // [{ name, percent }] for mice, headphones and the like.
    readonly property var devices: {
        var rows = []
        for (var i = 0; i < perRow.count; i++) {
            var o = perRow.objectAt(i)
            if (o)
                rows.push({ PrettyName: o.row.PrettyName, Percent: o.row.Percent, IsPowerSupply: o.row.IsPowerSupply })
        }
        // count is read so the list is rebuilt when a device comes or goes.
        return perRow.count >= 0 ? BatteryMath.peripherals(rows) : []
    }

    BatteryControlModel { id: battery }

    Instantiator {
        id: perRow
        model: battery
        delegate: QtObject {
            required property var model
            readonly property var row: model
        }
    }
}
