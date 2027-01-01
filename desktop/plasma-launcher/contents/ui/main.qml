/*
    Nizho launcher: a popup from the top bar with pinned apps, categories,
    search and the session buttons. The app list, search, pinned list and
    session actions come from Plasma's own models (the ones Kickoff uses), so
    installed apps, menu edits and pins behave the same as in stock Plasma.

    SPDX-License-Identifier: GPL-3.0-or-later
*/

import QtQuick
import org.kde.plasma.plasmoid
import org.kde.plasma.core as PlasmaCore
import org.kde.plasma.plasma5support as P5Support
import org.kde.kirigami as Kirigami
import org.kde.kwindowsystem
import org.kde.plasma.private.kicker as Kicker
import org.kde.plasma.workspace.dbus as DBus

PlasmoidItem {
    id: root

    readonly property Kicker.RootModel rootModel: Kicker.RootModel {
        autoPopulate: false
        appletInterface: root
        appNameFormat: 0 // name only; the description is shown on its own line
        flat: true
        sorted: true
        showSeparators: false
        showRootSeparator: false
        showTopLevelItems: false
        showAllApps: true
        showAllAppsCategorized: false
        showRecentApps: false
        showRecentDocs: false
        showPowerSession: false
        showFavoritesPlaceholder: true // row 0 stands for the pinned apps, as in Kickoff

        Component.onCompleted: {
            favoritesModel.initForClient("org.nizho.launcher.favorites.instance-" + Plasmoid.id)
            // Pins are shared by every launcher of the account, so an account
            // that already has pins keeps them. A new one gets the list in
            // kicker-extra-favoritesrc, which the image sets to Nizho's apps.
            if (!Plasmoid.configuration.favoritesPorted) {
                if (favoritesModel.count < 1) {
                    favoritesModel.portOldFavorites([])
                }
                Plasmoid.configuration.favoritesPorted = true
            }
        }
    }

    // Apps and settings only: no file, web or shell runners, so what the
    // search field says it searches is what it searches.
    readonly property Kicker.RunnerModel runnerModel: Kicker.RunnerModel {
        appletInterface: root
        runners: ["krunner_services", "krunner_systemsettings"]
        mergeResults: true
        favoritesModel: root.rootModel.favoritesModel
    }

    // Apps opened recently, from Plasma's own usage history, which stays on this
    // computer. It is only shown when the user turns it on.
    readonly property Kicker.RecentUsageModel recentModel: Kicker.RecentUsageModel {
        shownItems: Kicker.RecentUsageModel.OnlyApps
        ordering: Kicker.RecentUsageModel.Recent
    }

    // Tells the Ribbon Dock when the launcher opens and closes: its mark shows that the launcher is open, and only the
    // launcher knows that Esc closed it. Nothing is sent while another dock is in use.
    DBus.DBusServiceWatcher {
        id: ribbonDock
        busType: DBus.BusType.Session
        watchedService: "org.nizho.RibbonDock"
    }
    onExpandedChanged: {
        if (!ribbonDock.registered) return
        DBus.SessionBus.asyncCall({
            service: "org.nizho.RibbonDock", path: "/", iface: "org.nizho.RibbonDock",
            member: "LauncherShown", arguments: [new DBus.int32(Plasmoid.id), new DBus.bool(root.expanded)], signature: "(ib)"
        })
    }

    Kicker.ProcessRunner {
        id: processRunner
    }

    // Programs start through this helper, as from every widget (system/nizho-shell-run).
    P5Support.DataSource { id: run; engine: "executable"; onNewData: source => disconnectSource(source) }
    readonly property string shellRun: "/usr/libexec/nizho-shell-run "

    // Opens a line of SettingsPages.js.
    function openPlace(place) {
        if (place.opens === "desktop") {
            KWindowSystem.showingDesktop = true
        } else if (place.opens) {
            run.connectSource(shellRun + "cmd kcmshell6 " + place.opens)
        } else {
            run.connectSource(shellRun + "cmd env 'NIZHO_SETTINGS_PAGE=" + place.page + "' nizho-settings-gtk")
        }
    }

    // The mark's two grey side pieces vanish on the dark top bar, so the dark look uses a variant
    // with lighter greys. The look follows the colour scheme's background, so nothing is read from disk.
    readonly property string look: Kirigami.ColorUtils.brightnessForColor(Kirigami.Theme.backgroundColor) === Kirigami.ColorUtils.Dark ? "dark" : "light"

    // The start icon is the brand logo: always green, whatever the accent.
    Plasmoid.icon: "nizho-start" + (root.look === "dark" ? "-dark" : "")
    toolTipMainText: Plasmoid.title
    toolTipSubText: ""

    preferredRepresentation: compactRepresentation
    fullRepresentation: FullRepresentation {
        focus: true
    }

    Plasmoid.contextualActions: [
        PlasmaCore.Action {
            text: i18nc("@action:inmenu", "Edit Applications…")
            icon.name: "kmenuedit"
            visible: Plasmoid.immutability !== PlasmaCore.Types.SystemImmutable
            onTriggered: processRunner.runMenuEditor()
        }
    ]

    Component.onCompleted: {
        Plasmoid.activationTogglesExpanded = true
    }
}
