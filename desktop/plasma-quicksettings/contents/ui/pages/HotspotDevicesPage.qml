// The devices on this computer's hotspot, and the blocked ones.
//
// SPDX-License-Identifier: GPL-3.0-or-later

import QtQuick
import "../parts"

HotspotBase {
    id: page
    title: hotspot.w("devices")

    Message {
        visible: page.hotspot.silent
        t: page.t; iconName: "warning-circle"; iconColor: page.t.bad
        title: page.hotspot.w("no_answer")
        Button { t: page.t; ink: true; text: page.hotspot.w("try_again"); onClicked: { page.hotspot.again(); page.hotspot.readBlocked() } }
    }
    HotspotDevices { visible: !page.hotspot.silent && page.hotspot.state === "on"; first: true; t: page.t; hotspot: page.hotspot; page: page }
    HotspotBlocked { visible: !page.hotspot.silent; first: page.hotspot.state !== "on"; t: page.t; hotspot: page.hotspot; page: page }
}
