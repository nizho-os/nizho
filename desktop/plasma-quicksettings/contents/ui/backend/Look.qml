// Light or dark, as Settings > Appearance sees it: from the window colour the desktop's programs have now
// (theme.rs, is_light_scheme), whoever changed it. So the button never names a look that is only asked for.
// The switch itself is nizho-apply-look's, the one Settings uses.
//
// SPDX-License-Identifier: GPL-3.0-or-later

import QtQuick

Item {
    id: look
    visible: false
    width: 0
    height: 0

    property color ground: palette.window
    readonly property bool dark: luminance(ground) <= 0.18
    property string asked: ""               // pressed, and not on the screen yet

    signal wanted(string name)

    function lin(c) { return c <= 0.03928 ? c / 12.92 : Math.pow((c + 0.055) / 1.055, 2.4) }
    function luminance(c) { return 0.2126 * lin(c.r) + 0.7152 * lin(c.g) + 0.0722 * lin(c.b) }

    // Pressed again before anything has changed, the button still says the same: that is one switch, not two.
    function turn() {
        if (asked !== "") return
        asked = dark ? "light" : "dark"
        patience.restart()
        wanted(asked)
    }
    onDarkChanged: asked = ""

    SystemPalette { id: palette }
    // A switch that did not happen can be asked for again.
    Timer { id: patience; objectName: "patience"; interval: 2000; onTriggered: look.asked = "" }
}
