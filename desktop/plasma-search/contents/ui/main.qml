/*
    A round search button. It opens KRunner, which searches what KRunner is set up to search.

    SPDX-License-Identifier: GPL-3.0-or-later
*/

import QtQuick
import QtQuick.Layouts
import org.kde.plasma.plasmoid
import org.kde.plasma.core as PlasmaCore
import org.kde.plasma.plasma5support as P5Support
import org.kde.kirigami as Kirigami
import "Plate.js" as Plate

PlasmoidItem {
    id: root

    // The user's accent for the focus ring, re-read when the button gains focus.
    Accent { id: acc }
    preferredRepresentation: fullRepresentation
    Plasmoid.backgroundHints: PlasmaCore.Types.NoBackground

    // Every program a widget starts goes through this helper: apps get a systemd unit of their own and print
    // nothing back, short commands are time-limited and their output capped (system/nizho-shell-run).
    readonly property string shellRun: "/usr/libexec/nizho-shell-run "
    P5Support.DataSource { id: run; engine: "executable"; onNewData: (s, d) => disconnectSource(s) }
    // Opens Nizho's own launcher with its search field focused (raw KRunner looked like another system).
    function open() { run.connectSource(shellRun + "read 5 dbus-send --session --type=method_call --dest=org.kde.plasmashell /PlasmaShell org.kde.PlasmaShell.activateLauncherMenu") }

    fullRepresentation: Item {
        id: btn
        readonly property real side: Math.max(Kirigami.Units.gridUnit * 1.6, Math.min(root.height, root.width))
        Layout.minimumWidth: side; Layout.minimumHeight: side
        Layout.preferredWidth: side; Layout.preferredHeight: side
        activeFocusOnTab: true
        onActiveFocusChanged: if (activeFocus) acc.refresh()
        Accessible.role: Accessible.Button; Accessible.name: i18n("Search")
        Keys.onReturnPressed: root.open(); Keys.onSpacePressed: root.open()
        Rectangle {
            id: circle
            // A 36px bar leaves a widget 22px: the circle keeps its 28 and stands past that, as far above as below.
            anchors.centerIn: parent; width: Math.max(28, Math.min(parent.width, parent.height) - 4); height: width; radius: width / 2
            color: Plate.fill(Kirigami.Theme.textColor, ma.containsMouse || btn.activeFocus, 0.42, 0.16)
            border.color: btn.activeFocus ? acc.accent : Plate.edge(Kirigami.Theme.textColor)
            Kirigami.Icon { anchors.centerIn: parent; width: parent.width * 0.55; height: width; source: "edit-find"; color: Kirigami.Theme.textColor; isMask: true }
        }
        MouseArea { id: ma; anchors.centerIn: parent; width: parent.width; height: Math.max(parent.height, circle.height); hoverEnabled: true; cursorShape: Qt.PointingHandCursor; onClicked: root.open() }
    }
}
