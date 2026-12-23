// Power modes, what keeps the computer awake, and keeping it awake on purpose: the same calls KDE's own
// battery popup makes. Loaded with the Battery page.
//
// plasma-api: org.kde.plasma.private.batterymonitor PowerProfilesControl profiles activeProfile setProfile isSilent
// plasma-api: org.kde.plasma.private.batterymonitor InhibitionControl requestedInhibitions isManuallyInhibited inhibit uninhibit setInhibitionAllowed isSilent
// plasma-api-strings: org.kde.plasma.private.batterymonitor appName prettyName reason allowed
//
// SPDX-License-Identifier: GPL-3.0-or-later

import QtQuick
import org.kde.plasma.private.batterymonitor
import "../MenuText.js" as M

QtObject {
    id: power

    property QtObject modes: PowerProfilesControl { isSilent: true }
    property QtObject awake: InhibitionControl { isSilent: true }

    readonly property var profiles: modes.profiles          // empty without the power profiles service
    readonly property string profile: modes.activeProfile
    readonly property bool keptAwake: awake.isManuallyInhibited
    // Apps that asked to keep the computer awake and are still allowed to.
    readonly property var holders: {
        var out = [], all = awake.requestedInhibitions
        for (var i = 0; i < all.length; i++)
            if (all[i].allowed) out.push({ id: all[i].appName, icon: M.themeIcon(all[i].appName), name: all[i].prettyName || all[i].appName, reason: all[i].reason })
        return out
    }

    function setProfile(name) { modes.setProfile(name) }
    function letSleep(holder) { awake.setInhibitionAllowed(holder.id, holder.reason, false) }
    function keepAwake(on, reason) {
        if (on) awake.inhibit(reason)
        else awake.uninhibit()
    }
}
