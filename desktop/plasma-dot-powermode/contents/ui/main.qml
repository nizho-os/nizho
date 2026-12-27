// Dot power mode: three dot columns, 3, 5 and 7 high, the active profile lit; a column sets its profile.
// It only shows what Plasma reports as active: no guessing ahead of the daemon.
import QtQuick
import org.kde.plasma.plasmoid
import org.kde.plasma.core as PlasmaCore
import org.kde.plasma.private.batterymonitor as BM
import org.nizho.dot
import "text.js" as ModeText

PlasmoidItem {
    id: root
    Plasmoid.backgroundHints: PlasmaCore.Types.NoBackground
    preferredRepresentation: fullRepresentation

    BM.PowerProfilesControl { id: ppc }

    property bool errorShown: false
    Connections {
        target: ppc
        function onProfileErrorChanged() {
            if (ppc.profileError !== "") {
                root.errorShown = true
                errorTimer.restart()
            }
        }
    }
    Timer {
        id: errorTimer
        interval: 4000
        onTriggered: root.errorShown = false
    }

    readonly property bool usable: ModeText.available(ppc.isPowerProfileDaemonInstalled, ppc.profiles)
    readonly property string notice: ModeText.notice(ppc.isPowerProfileDaemonInstalled, ppc.profiles, errorShown,
                                                     ppc.profileHolds, ppc.activeProfile, ppc.inhibitionReason,
                                                     ppc.degradationReason, i18n)

    // A column is a profile the daemon reported; anything else is ignored.
    function choose(id) {
        if (usable && ppc.profiles.indexOf(id) !== -1 && id !== ppc.activeProfile)
            ppc.setProfile(id)
    }

    // The whole sentence behind the short word at the foot.
    toolTipMainText: i18n("Power mode")
    // It can name the app that holds a mode, and an app chooses its own name.
    toolTipTextFormat: Text.PlainText
    toolTipSubText: notice !== "" ? notice : ModeText.name(ppc.activeProfile, i18n)

    fullRepresentation: DotFrame {
        DotTile {
            id: tile
            anchors.fill: parent
            kind: "w"
            Accessible.role: Accessible.Grouping
            Accessible.name: ModeText.accessible(ppc.isPowerProfileDaemonInstalled, ppc.profiles, ppc.activeProfile,
                                                 "", i18n) + (root.usable && root.notice !== "" ? ". " + root.notice : "")

            DotLabel {
                x: Dot.padding
                y: Dot.snap(Dot.capY, tile.dpr)
                text: i18n("POWER")
                color: tile.sub
            }

            readonly property var rows: Dot.cardRows(7 * 12, tile.dpr)

            DotLevels {
                x: Dot.padding
                y: tile.rows.numY
                // With no modes the three columns stay unlit, so the tile keeps its rows.
                columns: ModeText.columns(root.usable ? ppc.profiles : ["power-saver", "balanced", "performance"],
                                          ppc.activeProfile, root.usable && ppc.inhibitionReason !== "", i18n)
                active: ppc.activeProfile
                enabled: root.usable
                fg: tile.fg
                dim: tile.dim
                onPicked: function (id) { root.choose(id) }
            }

            DotLabel {
                x: Dot.padding
                y: tile.rows.footY
                width: parent.width - Dot.padding * 2
                text: ModeText.foot(ppc.isPowerProfileDaemonInstalled, ppc.profiles, root.errorShown, ppc.profileHolds,
                                    ppc.activeProfile, ppc.degradationReason, i18n)
                color: tile.sub
                elide: Text.ElideRight
            }
        }
    }
}
