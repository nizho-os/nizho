/*
    Nizho Spaces: the virtual desktops as a hairline ridge. A click on a peak
    switches to that desktop. With a single desktop there is nothing to
    switch, so the widget hides itself.

    SPDX-License-Identifier: GPL-3.0-or-later
*/

import QtQuick
import QtQuick.Layouts
import org.kde.plasma.plasmoid
import org.kde.plasma.core as PlasmaCore
import org.kde.plasma.plasma5support as P5Support
import org.kde.kirigami as Kirigami
import org.kde.taskmanager as TaskManager

PlasmoidItem {
    id: root

    preferredRepresentation: fullRepresentation
    Plasmoid.status: vdi.numberOfDesktops > 1 ? PlasmaCore.Types.ActiveStatus
                                              : PlasmaCore.Types.HiddenStatus

    TaskManager.VirtualDesktopInfo { id: vdi }

    fullRepresentation: Ridge {
        id: ridge
        readonly property color ink: Kirigami.Theme.textColor
        // The user's accent. Read inside the window: outside one the theme has no highlight colour.
        Accent { id: acc }
        count: vdi.numberOfDesktops
        current: vdi.desktopIds.indexOf(vdi.currentDesktop)
        lineColor: Qt.alpha(Kirigami.Theme.textColor, 0.7)
        // Light bar text means a dark bar, where the accent itself shows; a light bar takes the darker one.
        markColor: 0.2126 * ink.r + 0.7152 * ink.g + 0.0722 * ink.b > 0.5 ? acc.accent : acc.accentText
        onActivated: function (index) { vdi.requestActivate(vdi.desktopIds[index]) }
        Layout.minimumWidth: implicitWidth
        Layout.preferredWidth: implicitWidth
    }
}
