// Takes "Show Alternatives..." out of the menu of the bar's clock. The other clocks have none of what the bar sets on
// this one (its date, its size, the Dot numbers), and a clock that was changed there does not get them back.
// Plasma makes the entry visible each time just before the menu opens, so it is hidden again at that moment.
//
// SPDX-License-Identifier: GPL-3.0-or-later
import QtQml

Instantiator {
    // The widgets of the bar: Plasmoid.containment.applets.
    property var applets: []

    model: Array.from(applets).filter(a => a && a.pluginName === "org.kde.plasma.digitalclock")
        .map(a => a.internalAction("alternatives")).filter(a => !!a)
    delegate: Connections {
        required property var modelData
        target: modelData
        function onVisibleChanged() { if (modelData.visible) modelData.visible = false }
    }
}
