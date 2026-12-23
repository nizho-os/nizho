// The keyboard layouts that are set up, and which is in use. Only there when there is more than one.
//
// plasma-api: org.kde.plasma.workspace.keyboardlayout KeyboardLayout layout layoutsList
// plasma-api: org.kde.plasma.workspace.keyboardlayout layoutNames shortName displayName longName
//
// SPDX-License-Identifier: GPL-3.0-or-later

import QtQuick
import org.kde.plasma.workspace.keyboardlayout

QtObject {
    id: layouts

    property QtObject keyboard: KeyboardLayout {}
    readonly property var all: keyboard.layoutsList
    readonly property int at: keyboard.layout
    readonly property bool several: !!all && all.length > 1 && at >= 0 && at < all.length
    readonly property string code: several ? String(all[at].shortName).toUpperCase() : ""
    readonly property var options: {
        var out = []
        for (var i = 0; several && i < all.length; i++)
            out.push({ key: String(i), label: String(all[i].displayName || all[i].longName || all[i].shortName) })
        return out
    }

    function pick(index) { keyboard.layout = index }
}
