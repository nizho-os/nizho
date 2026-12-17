/*
    Nizho Spaces: your spaces in the top bar. With more than one space it shows
    the ridge (one peak per space), the current space's icon and name, and a
    list to switch. With one space and several virtual desktops it shows the
    desktops as the ridge alone; with neither there is nothing to switch, so
    the widget hides itself.

    SPDX-License-Identifier: GPL-3.0-or-later
*/

import QtQuick
import QtQuick.Layouts
import org.kde.plasma.plasmoid
import org.kde.plasma.core as PlasmaCore
import org.kde.plasma.plasma5support as P5Support
import org.kde.kirigami as Kirigami
import org.kde.taskmanager as TaskManager
import org.kde.activities as Activities
import "spaces.js" as S

PlasmoidItem {
    id: root

    // A Space is a Plasma activity. The current one and the list come from ActivityInfo; the
    // model is only used to switch and to hear that something changed.
    property var spaces: []
    readonly property string mode: S.mode(ai.numberOfRunningActivities, vdi.numberOfDesktops)

    preferredRepresentation: compactRepresentation
    hideOnWindowDeactivate: true
    Plasmoid.status: mode === "hidden" ? PlasmaCore.Types.HiddenStatus : PlasmaCore.Types.ActiveStatus

    // The user's accent: the Plasma style's colours are Breeze's, but Breeze leaves the selection
    // colour out, so Kirigami's highlight comes from the user's colour scheme (accent included).
    Accent { id: acc }

    TaskManager.VirtualDesktopInfo { id: vdi }
    TaskManager.ActivityInfo { id: ai }
    Activities.ActivityModel { id: am }

    P5Support.DataSource { id: launcher; engine: "executable"; onNewData: (s, d) => disconnectSource(s) }

    function refresh() {
        spaces = S.spacesFrom(ai.runningActivities(), id => ai.activityName(id), id => ai.activityIcon(id))
    }
    function switchTo(id) {
        am.setCurrentActivity(id, function () {})
    }
    function openSettings() {
        root.expanded = false
        launcher.connectSource("nizho-settings")
    }

    Component.onCompleted: refresh()
    Connections {
        target: ai
        function onCurrentActivityChanged() { root.refresh() }
        function onNumberOfRunningActivitiesChanged() { root.refresh() }
        function onNamesOfRunningActivitiesChanged() { root.refresh() }
    }
    Connections {
        target: am
        function onRowsInserted() { root.refresh() }
        function onRowsRemoved() { root.refresh() }
        function onDataChanged() { root.refresh() }
        function onModelReset() { root.refresh() }
    }

    // Kirigami.Icon, as the pure-QtQuick views expect an icon item. isMask makes it take the text colour.
    Component {
        id: iconItem
        Kirigami.Icon {
            property string iconName
            property int iconSize
            property color iconColor
            source: iconName
            isMask: true
            color: iconColor
            implicitWidth: iconSize
            implicitHeight: iconSize
        }
    }

    compactRepresentation: SpacesBar {
        mode: root.mode
        spaces: root.spaces
        currentId: ai.currentActivity
        desktopCount: vdi.numberOfDesktops
        currentDesktop: vdi.desktopIds.indexOf(vdi.currentDesktop)
        lineColor: Qt.alpha(Kirigami.Theme.textColor, 0.7)
        markColor: acc.accent
        textColor: Kirigami.Theme.textColor
        textFont: Kirigami.Theme.defaultFont
        iconComponent: iconItem
        onSpaceActivated: function (id) { root.switchTo(id) }
        onDesktopActivated: function (index) { vdi.requestActivate(vdi.desktopIds[index]) }
        onListToggled: { if (root.mode === "spaces") root.expanded = !root.expanded }
        Layout.minimumWidth: implicitWidth
        Layout.preferredWidth: implicitWidth
    }

    fullRepresentation: SpaceList {
        id: spaceList
        spaces: root.spaces
        currentId: ai.currentActivity
        textColor: Kirigami.Theme.textColor
        dimColor: Kirigami.Theme.disabledTextColor
        accentColor: acc.accent
        hoverColor: Qt.alpha(Kirigami.Theme.textColor, 0.08)
        separatorColor: Qt.alpha(Kirigami.Theme.textColor, 0.08)
        textFont: Kirigami.Theme.defaultFont
        iconComponent: iconItem
        Layout.minimumWidth: implicitWidth
        Layout.preferredWidth: implicitWidth
        Layout.minimumHeight: implicitHeight
        Layout.preferredHeight: implicitHeight
        onChosen: function (id) { root.switchTo(id); root.expanded = false }
        onCloseRequested: root.expanded = false
        onNewSpace: root.openSettings()
        onEditSpaces: root.openSettings()
        Connections {
            target: root
            function onExpandedChanged() { if (root.expanded) spaceList.focusCurrent() }
        }
    }
}
