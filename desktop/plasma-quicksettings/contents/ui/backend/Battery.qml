// The computer's own battery, through KDE's own module (not the batteries of mice or phones).
//
// plasma-api: org.kde.plasma.private.battery BatteryControlModel hasInternalBatteries percent state pluggedIn smoothedRemainingMsec Charging FullyCharged
//
// SPDX-License-Identifier: GPL-3.0-or-later

import QtQuick
import org.kde.plasma.private.battery

QtObject {
    readonly property bool present: model.hasInternalBatteries
    readonly property int percent: model.percent
    readonly property bool charging: model.state === BatteryControlModel.Charging
    readonly property bool full: model.state === BatteryControlModel.FullyCharged
    readonly property bool pluggedIn: model.pluggedIn
    // Milliseconds until empty, or until full while charging. 0 = not known yet.
    readonly property double remaining: model.smoothedRemainingMsec

    property QtObject model: BatteryControlModel {}
}
