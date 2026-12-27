// The power modes, from the control Plasma's battery applet uses. Only what Plasma reports as active is
// shown: no guessing ahead of the daemon.
//
// plasma-api: org.kde.plasma.private.batterymonitor PowerProfilesControl isPowerProfileDaemonInstalled profiles activeProfile profileHolds degradationReason inhibitionReason profileError setProfile
//
// SPDX-License-Identifier: GPL-3.0-or-later

import QtQuick
import org.kde.plasma.private.batterymonitor as BM
import "PowerMath.js" as PowerMath

Item {
    id: data

    readonly property var profiles: ppc.profiles
    readonly property string activeProfile: ppc.activeProfile
    readonly property bool isPowerProfileDaemonInstalled: ppc.isPowerProfileDaemonInstalled
    readonly property var profileHolds: ppc.profileHolds
    readonly property string degradationReason: ppc.degradationReason
    readonly property string inhibitionReason: ppc.inhibitionReason
    // True for a few seconds after a change failed.
    property bool errorShown: false
    readonly property bool usable: PowerMath.available(isPowerProfileDaemonInstalled, profiles)
    readonly property string upcoming: usable ? PowerMath.next(profiles, activeProfile, inhibitionReason !== "") : ""

    function setProfile(id) { ppc.setProfile(id) }

    BM.PowerProfilesControl { id: ppc }

    Connections {
        target: ppc
        function onProfileErrorChanged() {
            if (ppc.profileError !== "") {
                data.errorShown = true
                errorTimer.restart()
            }
        }
    }
    Timer {
        id: errorTimer
        interval: 4000
        onTriggered: data.errorShown = false
    }
}
