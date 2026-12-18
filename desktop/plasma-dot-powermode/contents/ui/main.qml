// Dot power mode: shows the active power profile and moves to the next one on click, Space or Enter.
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
    readonly property string upcoming: usable ? ModeText.next(ppc.profiles, ppc.activeProfile, ppc.inhibitionReason !== "") : ""
    readonly property string notice: ModeText.notice(ppc.isPowerProfileDaemonInstalled, ppc.profiles, errorShown,
                                                     ppc.profileHolds, ppc.activeProfile, ppc.inhibitionReason,
                                                     ppc.degradationReason, i18n)

    function activate() {
        if (usable && upcoming !== "")
            ppc.setProfile(upcoming)
    }

    fullRepresentation: DotFrame {
        DotTile {
            id: tile
            anchors.fill: parent
            kind: "inv"
            interactive: root.usable

            Accessible.role: Accessible.Button
            Accessible.name: ModeText.accessible(ppc.isPowerProfileDaemonInstalled, ppc.profiles, ppc.activeProfile,
                                                 root.upcoming, i18n)
            Accessible.onPressAction: root.activate()

            Text {
                x: Dot.padding
                y: Dot.padding
                width: parent.width - Dot.padding * 2
                text: root.notice !== "" ? root.notice : i18n("POWER MODE")
                color: tile.fg
                font.family: Dot.labelFont
                font.capitalization: Font.AllUppercase
                font.pixelSize: Dot.captionSize
                font.letterSpacing: root.notice !== "" ? 0 : 0.8
                wrapMode: Text.WordWrap
                maximumLineCount: 3
                elide: Text.ElideRight
            }

            DotIcon {
                x: Dot.padding
                anchors.bottom: valueText.top
                anchors.bottomMargin: 6
                name: "speed-medium"
                width: 24
                height: 24
                fg: tile.fg
            }

            Text {
                id: valueText
                visible: root.usable
                x: Dot.padding
                width: parent.width - Dot.padding * 2
                anchors.bottom: parent.bottom
                anchors.bottomMargin: Dot.padding
                text: ModeText.label(ppc.activeProfile, i18n)
                color: tile.fg
                font.family: Dot.numberFont
                font.pixelSize: 15
                fontSizeMode: Text.HorizontalFit
                minimumPixelSize: 10
            }

            MouseArea {
                anchors.fill: parent
                enabled: root.usable
                cursorShape: root.usable ? Qt.PointingHandCursor : Qt.ArrowCursor
                onClicked: { tile.forceActiveFocus(); root.activate() }
            }

            Keys.onSpacePressed: root.activate()
            Keys.onReturnPressed: root.activate()
            Keys.onEnterPressed: root.activate()
        }
    }
}
